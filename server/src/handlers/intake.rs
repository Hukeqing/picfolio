use crate::common::env::AppConfig;
use crate::common::response::{KError, Success};
use crate::handlers::session::AuthedUser;
use crate::service::intake_service::{IntakeHistorySelection, IntakeService};
use crate::service::item_service::ItemService;
use crate::service::user_service::UserRole;
use actix_web::{HttpResponse, Responder, web};
use serde::{Deserialize, Serialize};
use std::fs;

fn require_admin(current: &AuthedUser) -> Result<(), KError> {
    if current.0.role < UserRole::ADMIN {
        return Err(KError::Forbidden);
    }
    Ok(())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeListQuery {
    page: Option<u32>,
    page_size: Option<u32>,
    status: Option<String>,
    q: Option<String>,
    artist_id: Option<String>,
    artist: Option<String>,
    provider: Option<String>,
}

pub async fn list_intakes(
    service: web::Data<IntakeService>,
    current: AuthedUser,
    query: web::Query<IntakeListQuery>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(service.list_page_filtered(
        current.0.id,
        query.page.unwrap_or(1),
        query.page_size.unwrap_or(50),
        query.status.as_deref(),
        query.q.as_deref(),
        query.artist_id.as_deref(),
        query.provider.as_deref(),
        query.artist.as_deref(),
    )?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManualIntakeInput {
    source_url: String,
    credential_id: Option<String>,
}

pub async fn create_intake(
    service: web::Data<IntakeService>,
    current: AuthedUser,
    input: web::Json<ManualIntakeInput>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(service.enqueue_manual(
        current.0.id,
        &input.source_url,
        input.credential_id.as_deref().unwrap_or_default(),
    )?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManualIntakeBatchInput {
    source_urls: Vec<String>,
    credential_id: Option<String>,
}

pub async fn batch_create_intakes(
    service: web::Data<IntakeService>,
    current: AuthedUser,
    input: web::Json<ManualIntakeBatchInput>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    let input = input.into_inner();
    let outcomes = web::block(move || {
        service.enqueue_manual_batch(
            current.0.id,
            &input.source_urls,
            input.credential_id.as_deref().unwrap_or_default(),
        )
    })
    .await
    .map_err(|error| KError::InternalServerError(error.to_string()))??;
    Success::json(serde_json::json!({ "results": outcomes }))
}

pub async fn get_intake(
    service: web::Data<IntakeService>,
    current: AuthedUser,
    path: web::Path<i64>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(service.get(current.0.id, *path)?)
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApproveInput {
    selected_media_indexes: Vec<usize>,
    create_diff_group: bool,
    #[serde(default)]
    selected_tag_ids: Vec<i64>,
}

async fn blocking_intake<T: Serialize + Send + 'static>(
    operation: impl FnOnce() -> Result<T, KError> + Send + 'static,
) -> Result<impl Responder, KError> {
    let result = web::block(operation)
        .await
        .map_err(|error| KError::InternalServerError(error.to_string()))??;
    Success::json(result)
}

pub async fn approve_intake(
    service: web::Data<IntakeService>,
    items: web::Data<ItemService>,
    config: web::Data<AppConfig>,
    current: AuthedUser,
    path: web::Path<i64>,
    input: web::Json<ApproveInput>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    blocking_intake(move || {
        service.approve_and_import(
            current.0.id,
            *path,
            &input.selected_media_indexes,
            input.create_diff_group,
            &input.selected_tag_ids,
            &config.cache_dir(),
            &items,
        )
    })
    .await
}

pub async fn reject_intake(
    service: web::Data<IntakeService>,
    config: web::Data<AppConfig>,
    current: AuthedUser,
    path: web::Path<i64>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    blocking_intake(move || service.review(current.0.id, *path, None, false, &config.cache_dir()))
        .await
}

pub async fn reopen_intake(
    config: web::Data<AppConfig>,
    service: web::Data<IntakeService>,
    current: AuthedUser,
    path: web::Path<i64>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    blocking_intake(move || service.reopen_review(current.0.id, *path, &config.cache_dir())).await
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RetryQuery {
    #[serde(default)]
    restore_hidden: bool,
}

pub async fn retry_intake(
    service: web::Data<IntakeService>,
    items: web::Data<ItemService>,
    config: web::Data<AppConfig>,
    path: web::Path<i64>,
    current: AuthedUser,
    query: web::Query<RetryQuery>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    blocking_intake(move || {
        service.retry_and_import(
            current.0.id,
            *path,
            query.restore_hidden,
            &config.cache_dir(),
            &items,
        )
    })
    .await
}

pub async fn batch_retry_intakes(
    service: web::Data<IntakeService>,
    items: web::Data<ItemService>,
    config: web::Data<AppConfig>,
    current: AuthedUser,
    input: web::Json<IntakeHistorySelection>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    blocking_intake(move || service.batch_retry(current.0.id, &input, &config.cache_dir(), &items))
        .await
}

pub async fn batch_hide_intakes(
    service: web::Data<IntakeService>,
    current: AuthedUser,
    input: web::Json<IntakeHistorySelection>,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(service.batch_hide(current.0.id, &input)?)
}

#[derive(Serialize)]
pub struct DeletedImportedIntakes {
    pub deleted_count: usize,
}

pub async fn delete_imported_intake(
    service: web::Data<IntakeService>,
    path: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    service.hide_history(current.0.id, *path)?;
    Success::empty()
}

pub async fn delete_all_imported_intakes(
    service: web::Data<IntakeService>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(DeletedImportedIntakes {
        deleted_count: service.hide_imported(current.0.id, None)?,
    })
}

pub async fn preview_intake_media(
    service: web::Data<IntakeService>,
    config: web::Data<AppConfig>,
    current: AuthedUser,
    path: web::Path<(i64, usize)>,
) -> Result<HttpResponse, KError> {
    require_admin(&current)?;
    let (id, index) = path.into_inner();
    let intake = service.get(current.0.id, id)?;
    let media = intake
        .media
        .get(index)
        .filter(|media| media.media_index == index)
        .ok_or_else(|| KError::NotFound("Media not found".into()))?;
    if media.staging_path.is_none() {
        return Err(KError::NotFound("Media not staged".into()));
    }
    let file = config
        .cache_dir()
        .join(format!("intake-staging/{id}/{index}/original"));
    let bytes = fs::read(file).map_err(|_| KError::NotFound("Staged media not found".into()))?;
    let mime = media
        .mime_type
        .as_deref()
        .filter(|value| value.starts_with("image/"))
        .unwrap_or("application/octet-stream");
    Ok(HttpResponse::Ok()
        .insert_header(("Cache-Control", "private, no-store"))
        .content_type(mime)
        .body(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::session::Session;
    use crate::test_support::TestDatabase;
    use actix_web::{body::to_bytes, test::TestRequest};
    use image::{DynamicImage, ImageFormat, Rgb, RgbImage};
    use rusqlite::params;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::{io::Cursor, sync::Arc};

    fn authed(role: UserRole) -> AuthedUser {
        AuthedUser(Arc::new(Session {
            id: 1,
            username: "admin".into(),
            role,
        }))
    }

    fn staged_intake(database: &TestDatabase, count: usize, duplicate: bool) -> i64 {
        let service = IntakeService::new(database.pool.clone());
        let conn = database.pool.get().unwrap();
        conn.execute(
            "INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, created_at, updated_at) VALUES (1, 'pixiv', '42', 'https://www.pixiv.net/artworks/42', 'resolving', 1, 1)", [],
        ).unwrap();
        let id = conn.last_insert_rowid();
        drop(conn);
        service
            .resolved(
                id,
                1,
                json!({"title":"作品 / 测试标题"}),
                (0..count)
                    .map(|index| format!("https://i.pximg.net/{index}.png"))
                    .collect(),
            )
            .unwrap();
        for index in 0..count {
            assert_eq!(service.claim_next().unwrap().unwrap().id, id);
            let image = DynamicImage::ImageRgb8(RgbImage::from_pixel(
                2,
                2,
                Rgb([if duplicate { 0 } else { index as u8 }, 30, 60]),
            ));
            let mut output = Cursor::new(Vec::new());
            image.write_to(&mut output, ImageFormat::Png).unwrap();
            let bytes = output.into_inner();
            let relative = format!("intake-staging/{id}/{index}/original");
            let path = database.config().cache_dir().join(&relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, &bytes).unwrap();
            service
                .media_staged(
                    id,
                    index,
                    &relative,
                    &format!("{:x}", Sha256::digest(&bytes)),
                    bytes.len() as i64,
                    "image/png",
                )
                .unwrap();
        }
        id
    }

    #[test]
    fn rejected_review_restores_complete_files_or_requeues_missing_files() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let cache = database.config().cache_dir();
        let id = staged_intake(&database, 2, false);
        service.review(1, id, None, false, &cache).unwrap();
        assert!(service.reopen_review(2, id, &cache).is_err());
        let restored = service.reopen_review(1, id, &cache).unwrap();
        assert_eq!(restored.status, "staged");
        assert!(restored.review_decision.is_none());
        assert!(
            restored
                .media
                .iter()
                .all(|m| m.selected.is_none() && m.status == "staged")
        );
        assert!(service.reopen_review(1, id, &cache).is_err());
        service.review(1, id, None, false, &cache).unwrap();
        fs::remove_file(cache.join(format!("intake-staging/{id}/1/original"))).unwrap();
        let queued = service.reopen_review(1, id, &cache).unwrap();
        assert_eq!(queued.status, "queued");
        assert!(queued.media.is_empty() && queued.media_count.is_none());
        assert!(!cache.join(format!("intake-staging/{id}")).exists());
        assert_eq!(service.claim_next().unwrap().unwrap().status, "resolving");
    }

    #[test]
    fn clearing_rejections_only_hides_rejected_history_and_prevents_reopening() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = staged_intake(&database, 1, false);
        let cache = database.config().cache_dir();
        let selection =
            serde_json::from_value(json!({"mode":"filter","filter":{"status":"rejected"}}))
                .unwrap();
        assert_eq!(service.batch_hide(1, &selection).unwrap().matched_count, 0);
        service.review(1, id, None, false, &cache).unwrap();
        assert_eq!(service.batch_hide(2, &selection).unwrap().matched_count, 0);
        assert_eq!(service.batch_hide(1, &selection).unwrap().success_count, 1);
        assert!(service.get(1, id).unwrap().history_hidden);
        assert!(service.reopen_review(1, id, &cache).is_err());
        assert_eq!(service.batch_hide(1, &selection).unwrap().matched_count, 0);
    }

    #[actix_web::test]
    async fn manual_intake_requires_admin() {
        let database = TestDatabase::new();
        let service = web::Data::new(IntakeService::new(database.pool.clone()));
        let input = web::Json(ManualIntakeInput {
            source_url: "https://www.pixiv.net/artworks/42".into(),
            credential_id: Some("test".into()),
        });
        assert!(matches!(
            create_intake(service.clone(), authed(UserRole::USER), input).await,
            Err(KError::Forbidden)
        ));
        let input = web::Json(ManualIntakeBatchInput {
            source_urls: vec!["https://www.pixiv.net/artworks/42".into()],
            credential_id: Some("test".into()),
        });
        assert!(matches!(
            batch_create_intakes(service, authed(UserRole::USER), input).await,
            Err(KError::Forbidden)
        ));
    }

    #[actix_web::test]
    async fn history_batch_controls_require_admin_and_validate_selection_shape() {
        let database = TestDatabase::new();
        let service = web::Data::new(IntakeService::new(database.pool.clone()));
        let selection = web::Json(IntakeHistorySelection::Ids { ids: vec![1] });
        assert!(matches!(
            batch_hide_intakes(service, authed(UserRole::USER), selection).await,
            Err(KError::Forbidden)
        ));
        assert!(
            serde_json::from_value::<IntakeHistorySelection>(
                json!({"mode":"ids","ids":[1],"filter":{}})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<IntakeHistorySelection>(
                json!({"mode":"filter","filter":{"q":"example"},"excluded_ids":[1]})
            )
            .is_ok()
        );
    }

    #[actix_web::test]
    async fn approval_returns_imported_media_with_title_tags_and_partial_group_without_a_worker() {
        let database = TestDatabase::new();
        let service = web::Data::new(IntakeService::new(database.pool.clone()));
        let items = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let id = staged_intake(&database, 3, false);
        let tag = database.insert_tag("approved-tag");
        let response = approve_intake(
            service.clone(),
            items.clone(),
            web::Data::from(database.config()),
            authed(UserRole::ADMIN),
            web::Path::from(id),
            web::Json(ApproveInput {
                selected_media_indexes: vec![2, 0],
                create_diff_group: true,
                selected_tag_ids: vec![tag],
            }),
        )
        .await
        .unwrap()
        .respond_to(&TestRequest::default().to_http_request());
        assert!(response.status().is_success());
        let body = to_bytes(response.into_body()).await.ok().unwrap();
        let result: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(result["status"], "imported");
        let record = service.get(1, id).unwrap();
        let cover = record.media[0].item_id.unwrap();
        assert_eq!(record.media[1].status, "skipped");
        assert!(record.media[1].item_id.is_none());
        for (sequence, index) in [(1, 0), (2, 2)] {
            let item = items
                .get_item_by_id(record.media[index].item_id.unwrap())
                .unwrap();
            assert_eq!(item.name, "作品 / 测试标题");
            let date = item.created_at.with_timezone(&chrono::Local);
            assert_eq!(
                item.file_path,
                format!(
                    "{}/{} {sequence:03}.png",
                    date.format("%Y/%m/%d"),
                    date.format("%Y-%m-%d")
                )
            );
            assert_eq!(item.diff_cover_id, Some(cover));
            assert_eq!(database.item_tag_ids(item.id), vec![tag]);
            assert_eq!(item.source_url[0].url, "https://www.pixiv.net/artworks/42");
        }
        assert!(service.claim_next().unwrap().is_none());
        assert!(matches!(
            approve_intake(
                service,
                items,
                web::Data::from(database.config()),
                authed(UserRole::ADMIN),
                web::Path::from(id),
                web::Json(ApproveInput {
                    selected_media_indexes: vec![0],
                    create_diff_group: false,
                    selected_tag_ids: vec![],
                })
            )
            .await,
            Err(KError::Conflict(_))
        ));
    }

    #[actix_web::test]
    async fn approval_conflict_is_failed_without_partial_items_and_can_be_reapproved() {
        let database = TestDatabase::new();
        let service = web::Data::new(IntakeService::new(database.pool.clone()));
        let items = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let id = staged_intake(&database, 2, true);
        assert!(matches!(
            approve_intake(
                service.clone(),
                items.clone(),
                web::Data::from(database.config()),
                authed(UserRole::ADMIN),
                web::Path::from(id),
                web::Json(ApproveInput {
                    selected_media_indexes: vec![0, 1],
                    create_diff_group: true,
                    selected_tag_ids: vec![],
                })
            )
            .await,
            Err(KError::Conflict(_))
        ));
        let record = service.get(1, id).unwrap();
        assert_eq!(record.status, "failed");
        assert_eq!(record.review_decision.as_deref(), Some("approved"));
        assert!(record.error.unwrap().contains("distinct Items"));
        assert!(record.media.iter().all(|media| media.item_id.is_none()));
        assert_eq!(
            database
                .pool
                .get()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM items", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(service.claim_next().unwrap().is_none());
        service
            .reopen_review(1, id, &database.config().cache_dir())
            .unwrap();
        approve_intake(
            service.clone(),
            items,
            web::Data::from(database.config()),
            authed(UserRole::ADMIN),
            web::Path::from(id),
            web::Json(ApproveInput {
                selected_media_indexes: vec![0, 1],
                create_diff_group: false,
                selected_tag_ids: vec![],
            }),
        )
        .await
        .unwrap();
        assert_eq!(service.get(1, id).unwrap().status, "imported");
    }

    #[actix_web::test]
    async fn retry_imports_locally_and_preserves_the_name_of_a_reused_item() {
        let database = TestDatabase::new();
        let service = web::Data::new(IntakeService::new(database.pool.clone()));
        let items = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let id = staged_intake(&database, 2, false);
        let bytes = fs::read(
            database
                .config()
                .cache_dir()
                .join(format!("intake-staging/{id}/0/original")),
        )
        .unwrap();
        items.insert_from_bytes(&bytes, 1).unwrap();
        let existing: i64 = database
            .pool
            .get()
            .unwrap()
            .query_row("SELECT id FROM items", [], |row| row.get(0))
            .unwrap();
        database
            .pool
            .get()
            .unwrap()
            .execute(
                "UPDATE items SET name = ?1 WHERE id = ?2",
                params!["自定义名称", existing],
            )
            .unwrap();
        items.soft_delete_item(existing, Some(1)).unwrap();
        assert!(matches!(
            approve_intake(
                service.clone(),
                items.clone(),
                web::Data::from(database.config()),
                authed(UserRole::ADMIN),
                web::Path::from(id),
                web::Json(ApproveInput {
                    selected_media_indexes: vec![0, 1],
                    create_diff_group: true,
                    selected_tag_ids: vec![],
                })
            )
            .await,
            Err(KError::Conflict(_))
        ));
        items.restore_item(existing).unwrap();
        retry_intake(
            service.clone(),
            items.clone(),
            web::Data::from(database.config()),
            web::Path::from(id),
            authed(UserRole::ADMIN),
            web::Query(RetryQuery::default()),
        )
        .await
        .unwrap();
        let record = service.get(1, id).unwrap();
        assert_eq!(record.status, "imported");
        assert_eq!(record.media[0].item_id, Some(existing));
        assert_eq!(items.get_item_by_id(existing).unwrap().name, "自定义名称");
        assert_eq!(
            items
                .get_item_by_id(record.media[1].item_id.unwrap())
                .unwrap()
                .name,
            "作品 / 测试标题"
        );
    }

    #[actix_web::test]
    async fn approval_requires_admin_before_mutating_the_intake() {
        let database = TestDatabase::new();
        let service = web::Data::new(IntakeService::new(database.pool.clone()));
        let id = staged_intake(&database, 1, false);
        assert!(matches!(
            approve_intake(
                service.clone(),
                web::Data::new(ItemService::new(database.pool.clone(), database.config())),
                web::Data::from(database.config()),
                authed(UserRole::MANAGER),
                web::Path::from(id),
                web::Json(ApproveInput {
                    selected_media_indexes: vec![0],
                    create_diff_group: false,
                    selected_tag_ids: vec![]
                })
            )
            .await,
            Err(KError::Forbidden)
        ));
        assert_eq!(service.get(1, id).unwrap().status, "staged");
    }
}
