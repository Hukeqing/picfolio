mod channels;
mod common;
#[allow(dead_code)]
mod crawler;
mod db;
mod events;
mod handlers;
mod import;
mod log;
mod service;
#[cfg(test)]
mod test_support;
mod worker;

use crate::common::env::{Environment, is_development_key, load_config};
use crate::handlers::job::{
    cancel_job, delete_job, get_job, list_jobs, pause_job, resume_job, retry_job, run_job_now,
    update_job_execution_config,
};
use crate::handlers::task::{
    start_eagle_job, start_file_index_scan, start_reimport_job, start_thumbnail_refresh_job,
};
use crate::handlers::timer::Timer;
use crate::handlers::{
    append_tag_alias, check_import_eagle, create_tag, delete_tag, get_version, list_tag_covers,
    list_tags, match_tags, merge_tags, set_tag_cover, update_tag_definition,
    update_tag_parents_batch,
};
use crate::service::connector_registry::ConnectorRegistry;
use crate::service::crawler_service::CrawlerService;
use crate::service::external_credential_service::ExternalCredentialService;
use crate::service::intake_service::IntakeService;
use crate::service::item_service::ItemService;
use crate::service::item_tag_service::ItemTagService;
use crate::service::job_service::JobService;
use crate::service::tag_service::TagService;
use crate::service::user_service::{INITIAL_ADMIN_PASSWORD_ENV, UserService};
use crate::worker::JobWorker;
use crate::worker::handlers::{
    CrawlerJobHandler, EagleImportJobHandler, FileIndexScanJobHandler, ReimportJobHandler,
    SnapshotJobHandler, ThumbnailRefreshJobHandler,
};
use actix_files::Files;
use actix_web::web::{Data, PayloadConfig};
use actix_web::{App, HttpResponse, HttpServer, web};
use handlers::{
    approve_intake, assign_diff_cover, batch_create_intakes, batch_hide_intakes,
    batch_retry_intakes, bind_item_tags_batch, change_diff_group_cover, check_user,
    create_diff_group, create_intake, create_item, delete_all_imported_intakes,
    delete_imported_intake, delete_item, dissolve_diff_group, download_item_original_file,
    get_intake, get_item_by_id, get_item_detail_file, get_item_snapshot_file, get_item_tags,
    get_item_tags_batch, get_items_paginated, list_deleted_items, list_intakes, login_user,
    merge_diff_groups, merge_images, preview_intake_media, purge_item, register_user,
    reject_intake, remove_diff_cover, reopen_intake, restore_item, retry_intake, update_item_name,
    update_item_source_url, update_password, update_role, update_username,
};
use std::sync::Arc;
use std::{fs, path::PathBuf};
use tui_banner::{Banner, Style};

#[actix_web::main]
async fn main() -> std::io::Result<()> {
    log::install_panic_hook();
    let banner = Banner::new("Picfolio")
        .expect("error creating the banner")
        .style(Style::WarmLuxury)
        .render();
    println!("{}", banner);

    let config = Arc::new(load_config().expect("Error loading config"));
    log::init_log(&config);
    if config.env == Environment::Prod && is_development_key(config.pixiv_encryption_key()) {
        panic!(
            "Production requires PICFOLIO_PIXIV_ENCRYPTION_KEY instead of the local development key"
        );
    }
    crawler::rate_limit::configure_pixiv(config.pixiv.request_interval_ms)
        .expect("Invalid Pixiv request rate configuration");

    let db_path: PathBuf = config.storage_root().join("database.db");
    if let Some(parent) = db_path.parent() {
        fs::create_dir_all(parent).expect("Create storage root failed");
    }
    ::log::info!("startup: initializing database and migrations");
    let previous_version = db::init_db(db_path.to_str().unwrap()).expect("Database init failed");
    ::log::info!("database previous version: {:?}", previous_version);
    let db_pool = db::DbPool::builder()
        .event_handler(Box::new(db::timing::PoolTiming))
        .max_size(32)
        .build(db::SqliteManager::new(&db_path))
        .expect("Database pool init failed");
    let user_service = UserService::new(db_pool.clone());
    user_service
        .initialize_admin(std::env::var(INITIAL_ADMIN_PASSWORD_ENV).ok().as_deref())
        .map_err(|error| std::io::Error::other(error.to_string()))?;
    let credential_service =
        ExternalCredentialService::new(db_pool.clone(), config.pixiv_encryption_key())
            .expect("Pixiv encryption configuration failed");
    // Register domain consumers before building the transactional event recorder.
    let job_service = JobService::new(db_pool.clone());
    let channel_service = channels::ChannelService::new(
        db_pool.clone(),
        config.clone(),
        Arc::new(channels::telegram::HttpTelegram::new().expect("Telegram HTTP client")),
    );
    let mut event_system = events::EventSystem::new(config.events.clone());
    channel_service
        .register(&mut event_system)
        .expect("Channel event hooks");
    let events = event_system
        .build(job_service.clone())
        .expect("Event configuration failed");
    let channel_service = channel_service.with_events(events.clone());
    let _channel_receivers = channel_service.start_receivers();
    let item_service =
        ItemService::new(db_pool.clone(), config.clone()).with_events(events.clone());
    let intake_service = IntakeService::new(db_pool.clone());
    let item_tag_service = ItemTagService::new(db_pool.clone()).with_events(events.clone());
    let tag_service = TagService::new(db_pool.clone());
    let event_dispatcher = events::EventDispatcher {
        publisher: events.clone(),
        db: db_pool.clone(),
    };
    event_dispatcher
        .ensure_job()
        .expect("Ensure event dispatch Job failed");
    config
        .crawler
        .validate()
        .expect("Invalid crawler configuration");
    for kind in [
        "fetch_intake",
        "pixiv_artist_scan",
        "subscription_scan",
        "subscription_scan:pixiv",
    ] {
        if config.jobs.kinds.contains_key(kind) {
            ::log::warn!("Deprecated Job configuration ignored: {}", kind);
        }
    }
    let registry = ConnectorRegistry::production();
    let crawler_service = CrawlerService::new(
        db_pool.clone(),
        credential_service.clone(),
        registry,
        intake_service.clone(),
        item_service.clone(),
        job_service.clone(),
        config.clone(),
    );
    let mut job_worker = JobWorker::new(job_service.clone());
    job_worker.register(Arc::new(event_dispatcher));
    job_worker.register(Arc::new(EagleImportJobHandler {
        jobs: job_service.clone(),
        tag_service: tag_service.clone(),
        item_service: item_service.clone(),
        item_tag_service: item_tag_service.clone(),
    }));
    job_worker.register(Arc::new(ReimportJobHandler {
        jobs: job_service.clone(),
        item_service: item_service.clone(),
    }));
    job_worker.register(Arc::new(SnapshotJobHandler {
        jobs: job_service.clone(),
        item_service: item_service.clone(),
    }));
    job_worker.register(Arc::new(ThumbnailRefreshJobHandler {
        jobs: job_service.clone(),
        item_service: item_service.clone(),
    }));
    job_worker.register(Arc::new(FileIndexScanJobHandler {
        db: db_pool.clone(),
        jobs: job_service.clone(),
        data_dir: config.data_dir(),
    }));
    job_worker.register(Arc::new(CrawlerJobHandler {
        crawler: crawler_service.clone(),
    }));
    let similarity = service::similarity::Similarity::new(db_pool.clone()).with_events(events);
    job_worker.register(Arc::new(worker::handlers::similarity::Analysis {
        db: db_pool.clone(),
        items: item_service.clone(),
        jobs: job_service.clone(),
    }));
    job_worker.configure_batch_execution_with_kinds(
        config.jobs.batch_size,
        config.jobs.max_batch_seconds,
        config
            .jobs
            .kinds
            .iter()
            .map(|(kind, settings)| {
                (
                    kind.clone(),
                    (
                        settings.batch_size,
                        settings.max_batch_seconds,
                        settings.schedule_interval_seconds,
                    ),
                )
            })
            .collect(),
    );
    job_service
        .ensure_periodic_snapshot_jobs()
        .expect("Ensure periodic snapshot job failed");
    ::log::info!("startup: recovering interrupted intake work");
    intake_service
        .reset_interrupted(&config.cache_dir())
        .expect("Reset interrupted intake work failed");
    db_pool.get().expect("database").execute("INSERT OR IGNORE INTO jobs(id,kind,status,trigger_type,payload,max_retries,scheduled_at,created_at) VALUES('periodic-similarity-0','similarity','queued','periodic','{}',3,?1,?1)", [chrono::Utc::now().timestamp()]).expect("similarity job");
    crawler_service.ensure_job().expect("Ensure crawler failed");
    job_service
        .initialize_execution_configs(&config)
        .expect("Initialize job configurations failed");
    ::log::info!("startup: starting workers and HTTP server");
    job_worker.start_with_concurrency(config.jobs.worker_concurrency);

    let result = HttpServer::new(move || {
        App::new()
            .wrap(Timer)
            .app_data(PayloadConfig::new(500 * 1024 * 1024))
            .app_data(Data::from(config.clone()))
            .app_data(Data::new(db_pool.clone()))
            .app_data(Data::new(user_service.clone()))
            .app_data(Data::new(credential_service.clone()))
            .app_data(Data::new(item_service.clone()))
            .app_data(Data::new(similarity.clone()))
            .app_data(Data::new(intake_service.clone()))
            .app_data(Data::new(item_tag_service.clone()))
            .app_data(Data::new(tag_service.clone()))
            .app_data(Data::new(job_service.clone()))
            .app_data(Data::new(channel_service.clone()))
            .app_data(Data::new(crawler_service.clone()))
            .service(
                web::scope("/api")
                    .configure(handlers::channel::routes)
                    .service(
                        web::scope("/credentials")
                            .route("/providers", web::get().to(handlers::credential::providers))
                            .route("", web::get().to(handlers::credential::list))
                            .route("", web::post().to(handlers::credential::create))
                            .route("/{id}/sync", web::get().to(handlers::credential::get_sync))
                            .route(
                                "/{id}/sync",
                                web::patch().to(handlers::credential::update_sync),
                            )
                            .route(
                                "/{id}/sync/run",
                                web::post().to(handlers::credential::run_sync),
                            )
                            .route(
                                "/{id}/sync/reset",
                                web::post().to(handlers::credential::reset_sync),
                            )
                            .route("/{id}", web::get().to(handlers::credential::get))
                            .route("/{id}", web::patch().to(handlers::credential::update))
                            .route("/{id}", web::delete().to(handlers::credential::delete))
                            .route(
                                "/{id}/default",
                                web::put().to(handlers::credential::set_default),
                            ),
                    )
                    .service(
                        web::scope("/intakes")
                            .route("", web::get().to(list_intakes))
                            .route("", web::post().to(create_intake))
                            .route("/imported", web::delete().to(delete_all_imported_intakes))
                            .route("/batch", web::post().to(batch_create_intakes))
                            .route("/batch/retry", web::post().to(batch_retry_intakes))
                            .route("/batch/hide", web::post().to(batch_hide_intakes))
                            .route("/{id}", web::get().to(get_intake))
                            .route("/{id}", web::delete().to(delete_imported_intake))
                            .route("/{id}/approve", web::post().to(approve_intake))
                            .route("/{id}/reject", web::post().to(reject_intake))
                            .route("/{id}/reopen-review", web::post().to(reopen_intake))
                            .route(
                                "/{id}/media/{index}/preview",
                                web::get().to(preview_intake_media),
                            )
                            .route("/{id}/retry", web::post().to(retry_intake)),
                    )
                    .service(
                        web::scope("/user")
                            .route("/register", web::post().to(register_user))
                            .route("/login", web::post().to(login_user))
                            .route("/check", web::get().to(check_user))
                            .route("/password", web::put().to(update_password))
                            .route("/username", web::put().to(update_username))
                            .route("/role", web::put().to(update_role)),
                    )
                    .service(
                        web::scope("/item")
                            .route("/similar", web::get().to(handlers::similarity::list))
                            .route("/similar", web::put().to(handlers::similarity::decide))
                            .route("/merge", web::put().to(merge_images))
                            .route("", web::post().to(create_item))
                            .route("/list", web::get().to(get_items_paginated))
                            .route("/daily-added", web::post().to(handlers::daily_added_counts))
                            .route("/trash", web::get().to(list_deleted_items))
                            .route(
                                "/trash/{id}/preview",
                                web::get().to(handlers::preview_deleted_item),
                            )
                            .route("/{id}/restore", web::post().to(restore_item))
                            .route("/{id}/purge", web::delete().to(purge_item))
                            .route("/{id}", web::get().to(get_item_by_id))
                            .route("/{id}", web::put().to(update_item_name))
                            .route("/{id}", web::delete().to(delete_item))
                            .route("/{id}/source-url", web::put().to(update_item_source_url))
                            .route("/detail/{id}", web::get().to(get_item_detail_file))
                            .route("/download/{id}", web::get().to(download_item_original_file))
                            .route("/snapshot/{id}", web::get().to(get_item_snapshot_file))
                            .route("/{id}/tags", web::get().to(get_item_tags))
                            .route("/tags/batch/list", web::post().to(get_item_tags_batch))
                            .route("/tags/batch", web::put().to(bind_item_tags_batch)),
                    )
                    .service(
                        web::scope("/diff-group")
                            .route("/create", web::put().to(create_diff_group))
                            .route("/merge", web::put().to(merge_diff_groups))
                            .route("/assign/{id}", web::put().to(assign_diff_cover))
                            .route("/remove/{id}", web::delete().to(remove_diff_cover))
                            .route("/dissolve/{id}", web::delete().to(dissolve_diff_group))
                            .route("/{id}/order", web::put().to(handlers::reorder_diff_group))
                            .route("/change/{id}/cover", web::put().to(change_diff_group_cover)),
                    )
                    .service(
                        web::scope("/jobs")
                            .route("", web::get().to(list_jobs))
                            .route("/{id}", web::get().to(get_job))
                            .route("/{id}/config", web::put().to(update_job_execution_config))
                            .route("/{id}/cancel", web::post().to(cancel_job))
                            .route("/{id}/retry", web::post().to(retry_job))
                            .route("/{id}/run-now", web::post().to(run_job_now))
                            .route("/{id}/pause", web::post().to(pause_job))
                            .route("/{id}/resume", web::post().to(resume_job))
                            .route("/{id}", web::delete().to(delete_job)),
                    )
                    .service(
                        web::scope("/import")
                            .route("/eagle", web::post().to(start_eagle_job))
                            .route("/eagle/check", web::post().to(check_import_eagle))
                            .route("/unsupported", web::post().to(start_reimport_job)),
                    )
                    .service(
                        web::scope("/snapshots")
                            .route("/refresh", web::post().to(start_thumbnail_refresh_job)),
                    )
                    .route("/file-index/scan", web::post().to(start_file_index_scan))
                    .service(
                        web::scope("/tag")
                            .route("/add", web::post().to(create_tag))
                            .route("/list", web::get().to(list_tags))
                            .route("/covers", web::post().to(list_tag_covers))
                            .route("/match", web::post().to(match_tags))
                            .route("/parents/batch", web::put().to(update_tag_parents_batch))
                            .route("/merge", web::put().to(merge_tags))
                            .route("/{id}", web::put().to(update_tag_definition))
                            .route("/{id}/aliases", web::post().to(append_tag_alias))
                            .route("/{id}/cover", web::put().to(set_tag_cover))
                            .route("/delete/{id}", web::post().to(delete_tag))
                            .default_service(web::route().to(api_not_found)),
                    )
                    .service(web::scope("/system").route("/version", web::get().to(get_version)))
                    .default_service(web::route().to(api_not_found)),
            )
            .service(Files::new("/", "./public").index_file("index.html"))
            .default_service(web::get().to(spa_index))
    })
    .workers(12)
    .bind(("0.0.0.0", 4510))
    .map_err(|error| {
        ::log::error!("startup: unable to bind HTTP server: {error}");
        error
    })?
    .run()
    .await;
    if let Err(error) = &result {
        ::log::error!("HTTP server stopped with an error: {error}");
    }
    result
}

async fn api_not_found() -> HttpResponse {
    HttpResponse::NotFound().body("API route not found")
}

async fn spa_index() -> actix_web::Result<actix_files::NamedFile> {
    Ok(actix_files::NamedFile::open("./public/index.html")?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::{App, http::StatusCode, test};

    #[actix_web::test]
    async fn unknown_api_routes_use_the_api_404_for_all_methods() {
        let app = test::init_service(
            App::new().service(web::scope("/api").default_service(web::route().to(api_not_found))),
        )
        .await;

        for request in [
            test::TestRequest::get().uri("/api/missing").to_request(),
            test::TestRequest::post().uri("/api/missing").to_request(),
        ] {
            let response = test::call_service(&app, request).await;
            assert_eq!(response.status(), StatusCode::NOT_FOUND);
            assert_eq!(test::read_body(response).await, "API route not found");
        }
    }
}
