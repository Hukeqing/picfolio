use crate::common::response::{KError, Success};
use crate::handlers::session::AuthedUser;
use crate::import::eagle::validate_eagle_library;
use crate::service::file_index::{FileIndexRange, JOB_KIND as FILE_INDEX_JOB_KIND};
use crate::service::item_service::{ItemService, SnapshotRefreshScope};
use crate::service::job_service::JobService;
use crate::service::user_service::UserRole;
#[cfg(test)]
use crate::worker::handlers::{
    EagleImportJobHandler, ReimportJobHandler, SnapshotJobHandler, ThumbnailRefreshJobHandler,
};
use crate::worker::handlers::{EagleImportPayload, ReimportUnsupportedPayload};
#[cfg(test)]
use crate::worker::{JobContext, JobHandler, JobStep};
#[cfg(test)]
use crate::{service::item_tag_service::ItemTagService, service::tag_service::TagService};
use actix_web::{Responder, web};
use chrono::NaiveDate;
use serde::Deserialize;
use serde_json::json;
use std::path::PathBuf;

#[derive(Deserialize)]
pub struct EagleImportRequest {
    pub root_dir: String,
    pub folder_prefix: Option<String>,
    #[serde(default)]
    pub skip_tag_import: bool,
}

#[derive(Deserialize)]
pub struct ReimportUnsupportedRequest {
    pub year: i32,
    pub month: Option<u32>,
    pub day: Option<u32>,
}

#[derive(Deserialize)]
pub struct ThumbnailRefreshRequest {
    pub start_item_id: Option<i64>,
    pub end_item_id: Option<i64>,
    pub created_at_start: Option<i64>,
    pub created_at_end: Option<i64>,
}

pub async fn start_eagle_job(
    jobs: web::Data<JobService>,
    req: web::Json<EagleImportRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    let root_dir = PathBuf::from(req.root_dir.trim());
    validate_eagle_library(&root_dir)?;
    let folder_prefix = req
        .folder_prefix
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_owned);
    let payload = serde_json::to_value(EagleImportPayload {
        root_dir: root_dir.to_string_lossy().into_owned(),
        folder_prefix,
        skip_tag_import: req.skip_tag_import,
        creator: current.0.id,
    })?;
    create_response(jobs.create("eagle_import", "manual", payload, Some(current.0.id))?)
}

pub async fn start_reimport_job(
    jobs: web::Data<JobService>,
    req: web::Json<ReimportUnsupportedRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    if req.year <= 0 {
        return Err(KError::BadRequest("year must be greater than 0".into()));
    }
    if req.day.is_some() && req.month.is_none() {
        return Err(KError::BadRequest(
            "month is required when day is set".into(),
        ));
    }
    if let Some(month) = req.month {
        if !(1..=12).contains(&month) {
            return Err(KError::BadRequest("month must be between 1 and 12".into()));
        }
        if let Some(day) = req.day {
            if NaiveDate::from_ymd_opt(req.year, month, day).is_none() {
                return Err(KError::BadRequest("invalid year, month, or day".into()));
            }
        }
    }
    let payload = serde_json::to_value(ReimportUnsupportedPayload {
        year: req.year,
        month: req.month,
        day: req.day,
        creator: current.0.id,
    })?;
    create_response(jobs.create(
        "reimport_unsupported",
        "manual",
        payload,
        Some(current.0.id),
    )?)
}

pub async fn start_file_index_scan(
    jobs: web::Data<JobService>,
    req: web::Json<FileIndexRange>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    req.validated()?;
    create_response(jobs.create(
        FILE_INDEX_JOB_KIND,
        "manual",
        serde_json::to_value(req.into_inner())?,
        Some(current.0.id),
    )?)
}

pub async fn start_thumbnail_refresh_job(
    jobs: web::Data<JobService>,
    item_service: web::Data<ItemService>,
    req: web::Json<ThumbnailRefreshRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    validate_thumbnail_refresh_request(&req)?;
    let scope: SnapshotRefreshScope = item_service.create_snapshot_refresh_scope(
        req.start_item_id,
        req.end_item_id,
        req.created_at_start,
        req.created_at_end,
    )?;
    create_response(jobs.create(
        "refresh_thumbnails",
        "manual",
        serde_json::to_value(scope)?,
        Some(current.0.id),
    )?)
}

fn validate_thumbnail_refresh_request(req: &ThumbnailRefreshRequest) -> Result<(), KError> {
    for (name, value) in [
        ("start_item_id", req.start_item_id),
        ("end_item_id", req.end_item_id),
        ("created_at_start", req.created_at_start),
        ("created_at_end", req.created_at_end),
    ] {
        if value.is_some_and(|value| value <= 0) {
            return Err(KError::BadRequest(format!("{name} must be greater than 0")));
        }
    }
    if req
        .start_item_id
        .zip(req.end_item_id)
        .is_some_and(|(start, end)| start > end)
    {
        return Err(KError::BadRequest(
            "start_item_id must not be greater than end_item_id".into(),
        ));
    }
    if req
        .created_at_start
        .zip(req.created_at_end)
        .is_some_and(|(start, end)| start > end)
    {
        return Err(KError::BadRequest(
            "created_at_start must not be greater than created_at_end".into(),
        ));
    }
    Ok(())
}

fn create_response(id: String) -> Result<actix_web::HttpResponse, KError> {
    Success::json(json!({"job_id": id, "status": "queued"}))
}

fn require_admin(current: &AuthedUser) -> Result<(), KError> {
    if current.0.role < UserRole::ADMIN {
        return Err(KError::Forbidden);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::session::Session;
    use crate::test_support::TestDatabase;
    use image::codecs::png::PngEncoder;
    use image::{ColorType, ImageEncoder};
    use std::fs;
    use std::sync::Arc;

    fn authed(role: UserRole) -> AuthedUser {
        AuthedUser(Arc::new(Session {
            id: role as i32,
            username: "test-user".into(),
            role,
        }))
    }

    fn png_bytes(color: [u8; 3]) -> Vec<u8> {
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&color, 1, 1, ColorType::Rgb8.into())
            .unwrap();
        bytes
    }

    fn large_png_bytes(color: [u8; 3]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let pixels = std::iter::repeat_n(color, 400 * 400)
            .flatten()
            .collect::<Vec<_>>();
        PngEncoder::new(&mut bytes)
            .write_image(&pixels, 400, 400, ColorType::Rgb8.into())
            .unwrap();
        bytes
    }

    fn write_eagle_fixture(root: &std::path::Path) {
        fs::create_dir_all(root.join("images/A-one")).unwrap();
        fs::create_dir_all(root.join("images/B-two")).unwrap();
        fs::write(
            root.join("metadata.json"),
            serde_json::to_vec(&json!({
                "folders": [],
                "tagsGroups": [{"name": "Group", "tags": ["Tag"]}]
            }))
            .unwrap(),
        )
        .unwrap();
        for (directory, name, color) in [
            ("A-one", "one", [11, 12, 13]),
            ("B-two", "two", [21, 22, 23]),
        ] {
            let item_root = root.join("images").join(directory);
            fs::write(
                item_root.join("metadata.json"),
                serde_json::to_vec(&json!({
                    "name": name,
                    "ext": "png",
                    "tags": ["Tag"],
                    "folders": [],
                    "isDeleted": false,
                    "url": "",
                    "btime": 1_700_000_000_000u64,
                    "mtime": 1_700_000_000_000u64
                }))
                .unwrap(),
            )
            .unwrap();
            fs::write(item_root.join(format!("{name}.png")), png_bytes(color)).unwrap();
        }
    }

    #[actix_web::test]
    async fn job_start_endpoints_require_admin_and_validate_requests() {
        let database = TestDatabase::new();
        let jobs = web::Data::new(JobService::new(database.pool.clone()));
        let item_service =
            web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let scan = |start_date, end_date| {
            web::Json(FileIndexRange {
                start_date: format!("2025-01-{start_date:02}"),
                end_date: format!("2025-01-{end_date:02}"),
            })
        };
        let forbidden =
            start_file_index_scan(jobs.clone(), scan(1, 2), authed(UserRole::MANAGER)).await;
        assert!(matches!(forbidden, Err(KError::Forbidden)));
        let invalid =
            start_file_index_scan(jobs.clone(), scan(2, 1), authed(UserRole::ADMIN)).await;
        assert!(matches!(invalid, Err(KError::BadRequest(_))));

        let bad_year = start_reimport_job(
            jobs.clone(),
            web::Json(ReimportUnsupportedRequest {
                year: 0,
                month: None,
                day: None,
            }),
            authed(UserRole::ADMIN),
        )
        .await;
        assert!(matches!(bad_year, Err(KError::BadRequest(_))));

        let missing_root = start_eagle_job(
            jobs.clone(),
            web::Json(EagleImportRequest {
                root_dir: database
                    .config()
                    .storage_root()
                    .join("missing")
                    .to_string_lossy()
                    .into_owned(),
                folder_prefix: None,
                skip_tag_import: false,
            }),
            authed(UserRole::ADMIN),
        )
        .await;
        assert!(matches!(missing_root, Err(KError::BadRequest(_))));

        let invalid_library = start_eagle_job(
            jobs.clone(),
            web::Json(EagleImportRequest {
                root_dir: database
                    .config()
                    .storage_root()
                    .to_string_lossy()
                    .into_owned(),
                folder_prefix: None,
                skip_tag_import: false,
            }),
            authed(UserRole::ADMIN),
        )
        .await;
        assert!(matches!(invalid_library, Err(KError::BadRequest(_))));

        for request in [
            ThumbnailRefreshRequest {
                start_item_id: Some(3),
                end_item_id: Some(2),
                created_at_start: None,
                created_at_end: None,
            },
            ThumbnailRefreshRequest {
                start_item_id: None,
                end_item_id: None,
                created_at_start: Some(2),
                created_at_end: Some(1),
            },
            ThumbnailRefreshRequest {
                start_item_id: Some(0),
                end_item_id: None,
                created_at_start: None,
                created_at_end: None,
            },
        ] {
            assert!(matches!(
                start_thumbnail_refresh_job(
                    jobs.clone(),
                    item_service.clone(),
                    web::Json(request),
                    authed(UserRole::ADMIN),
                )
                .await,
                Err(KError::BadRequest(_))
            ));
        }
    }

    #[actix_web::test]
    async fn reimport_job_rejects_invalid_calendar_scopes() {
        let database = TestDatabase::new();
        let jobs = web::Data::new(JobService::new(database.pool.clone()));

        for request in [
            ReimportUnsupportedRequest {
                year: 2026,
                month: Some(13),
                day: None,
            },
            ReimportUnsupportedRequest {
                year: 2026,
                month: None,
                day: Some(1),
            },
            ReimportUnsupportedRequest {
                year: 2025,
                month: Some(2),
                day: Some(29),
            },
        ] {
            assert!(matches!(
                start_reimport_job(jobs.clone(), web::Json(request), authed(UserRole::ADMIN)).await,
                Err(KError::BadRequest(_))
            ));
        }
        assert_eq!(
            jobs.list_page(None, Some("reimport_unsupported"), None, 1, 20)
                .unwrap()
                .total,
            0
        );
    }

    #[test]
    fn snapshot_handler_resumes_from_checkpoint_and_reports_progress() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        item_service
            .insert_from_bytes(&large_png_bytes([1, 2, 3]), 1)
            .unwrap();
        item_service
            .insert_from_bytes(&large_png_bytes([4, 5, 6]), 1)
            .unwrap();
        let ids = item_service.list_item_ids().unwrap();
        let jobs = JobService::new(database.pool.clone());
        let payload = json!({});
        let job_id = jobs
            .create(
                "generate_missing_snapshots",
                "periodic",
                payload.clone(),
                Some(1),
            )
            .unwrap();
        let handler = SnapshotJobHandler {
            jobs: jobs.clone(),
            item_service,
        };

        let first = handler
            .execute(JobContext::new(
                job_id.clone(),
                payload.clone(),
                json!({}),
                1,
            ))
            .unwrap();
        assert!(matches!(first, JobStep::Reschedule(_)));
        let record = jobs.get(&job_id).unwrap().unwrap();
        assert_eq!(
            record.checkpoint,
            json!({"last_item_id": ids[0], "processed": 1, "total": 1})
        );
        let progress = record.progress.unwrap();
        assert_eq!((progress.current, progress.total), (1, 1));

        let second = handler
            .execute(JobContext::new(
                job_id.clone(),
                payload,
                record.checkpoint,
                1,
            ))
            .unwrap();
        assert!(matches!(second, JobStep::Reschedule(_)));
        let progress = jobs.get(&job_id).unwrap().unwrap().progress.unwrap();
        assert_eq!((progress.current, progress.total), (2, 2));
    }

    #[test]
    fn thumbnail_refresh_handler_uses_a_fixed_scope_and_reports_progress() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        item_service
            .insert_from_bytes(&large_png_bytes([1, 2, 3]), 1)
            .unwrap();
        item_service
            .insert_from_bytes(&large_png_bytes([4, 5, 6]), 1)
            .unwrap();
        let ids = item_service.list_item_ids().unwrap();
        let scope = item_service
            .create_snapshot_refresh_scope(Some(ids[0] as i64), None, None, None)
            .unwrap();
        assert_eq!(scope.upper_item_id, ids[1] as i64);

        let jobs = JobService::new(database.pool.clone());
        let payload = serde_json::to_value(scope).unwrap();
        let job_id = jobs
            .create("refresh_thumbnails", "manual", payload.clone(), Some(1))
            .unwrap();
        let handler = ThumbnailRefreshJobHandler {
            jobs: jobs.clone(),
            item_service,
        };

        let first = handler
            .execute(JobContext::new(
                job_id.clone(),
                payload.clone(),
                json!({}),
                1,
            ))
            .unwrap();
        assert_eq!(first, JobStep::Continue);
        let first_record = jobs.get(&job_id).unwrap().unwrap();
        let first_progress = first_record.progress.as_ref().unwrap();
        assert_eq!((first_progress.current, first_progress.total), (1, 2));

        let second = handler
            .execute(JobContext::new(
                job_id.clone(),
                payload.clone(),
                first_record.checkpoint,
                1,
            ))
            .unwrap();
        assert_eq!(second, JobStep::Continue);
        let second_record = jobs.get(&job_id).unwrap().unwrap();

        let complete = handler
            .execute(JobContext::new(
                job_id,
                payload,
                second_record.checkpoint,
                1,
            ))
            .unwrap();
        assert!(matches!(complete, JobStep::Complete(_)));
    }

    #[test]
    fn periodic_snapshot_job_cannot_be_cancelled() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        item_service
            .insert_from_bytes(&large_png_bytes([7, 8, 9]), 1)
            .unwrap();
        let jobs = JobService::new(database.pool.clone());
        let payload = json!({});
        let job_id = jobs
            .create(
                "generate_missing_snapshots",
                "periodic",
                payload.clone(),
                Some(1),
            )
            .unwrap();
        jobs.claim_next("test-worker").unwrap().unwrap();
        assert!(matches!(
            jobs.request_cancel(&job_id),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn snapshot_handler_skips_bad_files_without_failing_the_periodic_job() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        item_service
            .insert_from_bytes(&png_bytes([7, 8, 9]), 1)
            .unwrap();
        let item_id = item_service.list_item_ids().unwrap()[0];
        let source = item_service.get_item_original_file(item_id as i32).unwrap();
        fs::remove_file(source).unwrap();
        let conn = database.pool.get().unwrap();
        conn.execute(
            "UPDATE items SET width = 400, height = 400 WHERE id = ?1",
            rusqlite::params![item_id],
        )
        .unwrap();
        drop(conn);

        let jobs = JobService::new(database.pool.clone());
        let payload = json!({});
        let job_id = jobs
            .create(
                "generate_missing_snapshots",
                "periodic",
                payload.clone(),
                Some(1),
            )
            .unwrap();
        let handler = SnapshotJobHandler {
            jobs: jobs.clone(),
            item_service,
        };

        let step = handler
            .execute(JobContext::new(
                job_id.clone(),
                payload.clone(),
                json!({}),
                1,
            ))
            .unwrap();
        assert!(matches!(step, JobStep::Reschedule(_)));
        let record = jobs.get(&job_id).unwrap().unwrap();
        assert_eq!(record.checkpoint["failures"][0]["item_id"], item_id);
        assert_eq!(record.checkpoint["failures"][0]["attempts"], 1);
        assert_eq!(
            record.progress.unwrap().message.as_deref(),
            Some("1 item(s) skipped")
        );

        for _ in 0..2 {
            let record = jobs.get(&job_id).unwrap().unwrap();
            handler
                .execute(JobContext::new(
                    job_id.clone(),
                    payload.clone(),
                    record.checkpoint,
                    1,
                ))
                .unwrap();
        }
        let abandoned = jobs.get(&job_id).unwrap().unwrap();
        assert_eq!(abandoned.checkpoint["failures"][0]["attempts"], 3);
        assert_eq!(abandoned.checkpoint["failures"][0]["abandoned"], true);
    }

    #[test]
    fn eagle_handler_resumes_batches_and_accumulates_import_stats() {
        let database = TestDatabase::new();
        let root = database.config().storage_root().join("jobs.library");
        write_eagle_fixture(&root);
        let jobs = JobService::new(database.pool.clone());
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let payload = json!({
            "root_dir": root,
            "folder_prefix": null,
            "skip_tag_import": false,
            "creator": 9
        });
        let job_id = jobs
            .create("eagle_import", "manual", payload.clone(), Some(9))
            .unwrap();
        let handler = EagleImportJobHandler {
            jobs: jobs.clone(),
            tag_service: TagService::new(database.pool.clone()),
            item_service: item_service.clone(),
            item_tag_service: ItemTagService::new(database.pool.clone()),
        };

        assert_eq!(
            handler
                .execute(JobContext::new(
                    job_id.clone(),
                    payload.clone(),
                    json!({}),
                    1,
                ))
                .unwrap(),
            JobStep::Continue
        );
        let first = jobs.get(&job_id).unwrap().unwrap();
        assert_eq!(first.checkpoint["next_index"], 1);
        assert_eq!(first.checkpoint["stats"]["items_imported"], 1);
        assert_eq!(first.progress.unwrap().current, 1);

        let outcome = handler
            .execute(JobContext::new(
                job_id.clone(),
                payload,
                first.checkpoint,
                1,
            ))
            .unwrap();
        let JobStep::Complete(stats) = outcome else {
            panic!("second Eagle batch should complete");
        };
        assert_eq!(stats["items_imported"], 2);
        assert_eq!(stats["tag_import"]["created"], 2);
        assert_eq!(item_service.list_item_ids().unwrap().len(), 2);
        let progress = jobs.get(&job_id).unwrap().unwrap().progress.unwrap();
        assert_eq!((progress.current, progress.total), (2, 2));
    }

    #[test]
    fn reimport_handler_tracks_processed_files_when_successes_shrink_the_scan_list() {
        let database = TestDatabase::new();
        let scan_root = database.config().data_dir().join("2025/02/03");
        fs::create_dir_all(&scan_root).unwrap();
        fs::write(scan_root.join("a.bin"), png_bytes([31, 32, 33])).unwrap();
        fs::write(scan_root.join("b.bin"), b"unsupported").unwrap();
        let jobs = JobService::new(database.pool.clone());
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let payload = json!({"year": 2025, "month": 2, "day": 3, "creator": 6});
        let job_id = jobs
            .create("reimport_unsupported", "manual", payload.clone(), Some(6))
            .unwrap();
        let handler = ReimportJobHandler {
            jobs: jobs.clone(),
            item_service: item_service.clone(),
        };

        assert_eq!(
            handler
                .execute(JobContext::new(
                    job_id.clone(),
                    payload.clone(),
                    json!({}),
                    1,
                ))
                .unwrap(),
            JobStep::Continue
        );
        let first = jobs.get(&job_id).unwrap().unwrap();
        assert_eq!(first.checkpoint["next_index"], 0);
        assert_eq!(first.checkpoint["processed"], 1);
        assert_eq!(first.checkpoint["total"], 2);

        let outcome = handler
            .execute(JobContext::new(
                job_id.clone(),
                payload,
                first.checkpoint,
                1,
            ))
            .unwrap();
        let JobStep::Complete(stats) = outcome else {
            panic!("second reimport batch should complete");
        };
        assert_eq!(stats["scanned"], 2);
        assert_eq!(stats["reimported"], 1);
        assert_eq!(item_service.list_item_ids().unwrap().len(), 1);
        let progress = jobs.get(&job_id).unwrap().unwrap().progress.unwrap();
        assert_eq!((progress.current, progress.total), (2, 2));
    }
}
