use crate::common::response::KError;
use crate::db::DbPool;
use crate::service::file_index::{FileIndexRange, FileIndexReport, JOB_KIND};
use crate::service::job_service::JobService;
use crate::worker::{JobContext, JobHandler, JobStep};
use chrono::Days;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Default, Deserialize, Serialize)]
#[serde(default)]
struct Checkpoint {
    days_checked: usize,
    report: FileIndexReport,
}

pub struct FileIndexScanJobHandler {
    pub db: DbPool,
    pub jobs: JobService,
    pub data_dir: PathBuf,
}

impl JobHandler for FileIndexScanJobHandler {
    fn kind(&self) -> &'static str {
        JOB_KIND
    }

    fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
        let range: FileIndexRange = serde_json::from_value(context.payload.clone())?;
        let (start, total) = range.validated()?;
        let mut checkpoint: Checkpoint = serde_json::from_value(context.checkpoint.clone())?;
        let end = (checkpoint.days_checked + context.batch_size).min(total);
        for offset in checkpoint.days_checked..end {
            if context.should_yield() {
                break;
            }
            if self.jobs.is_cancel_requested(&context.job_id)? {
                return Ok(JobStep::Cancel);
            }
            let day = start + Days::new(offset as u64);
            checkpoint
                .report
                .scan_day(&self.db, &self.data_dir, day)
                .map_err(|error| KError::InternalServerError(format!("{day} 扫描失败：{error}")))?;
            checkpoint.days_checked += 1;
        }
        if self.jobs.is_cancel_requested(&context.job_id)? {
            return Ok(JobStep::Cancel);
        }
        let saved = self.jobs.update_checkpoint_claimed(
            &context.job_id,
            context.lease_id.as_deref(),
            &serde_json::to_value(&checkpoint)?,
            checkpoint.days_checked,
            total,
            None,
        )?;
        if !saved {
            return Err(KError::Conflict("文件索引扫描任务租约已失效".into()));
        }
        if checkpoint.days_checked == total {
            Ok(JobStep::Complete(serde_json::to_value(checkpoint.report)?))
        } else {
            Ok(JobStep::Continue)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::file_type::FileType;
    use crate::test_support::TestDatabase;
    use serde_json::json;
    use std::fs;

    #[test]
    fn resumes_across_dates_and_reports_both_directions_without_touching_files() {
        let database = TestDatabase::new();
        let jobs = JobService::new(database.pool.clone());
        let data_dir = database.config().data_dir();
        for folder in ["2025/01/31", "2025/02/02"] {
            fs::create_dir_all(data_dir.join(folder)).unwrap();
        }
        let kept = "2025/01/31/in-trash.png";
        let missing = "2025/02/01/missing.png";
        fs::write(data_dir.join(kept), b"keep").unwrap();
        fs::write(data_dir.join("2025/02/02/outside.png"), b"outside").unwrap();
        for i in 0..23 {
            fs::write(
                data_dir.join(format!("2025/01/31/orphan-{i}.png")),
                b"orphan",
            )
            .unwrap();
        }
        for (path, deleted_at) in [(kept, Some(1)), (missing, None)] {
            let id = database.insert_item(path, FileType::PNG);
            database
                .pool
                .get()
                .unwrap()
                .execute(
                    "UPDATE items SET file_path = ?1, deleted_at = ?2 WHERE id = ?3",
                    rusqlite::params![path, deleted_at, id],
                )
                .unwrap();
        }

        let payload = json!({"start_date": "2025-01-31", "end_date": "2025-02-01"});
        let id = jobs
            .create(JOB_KIND, "manual", payload.clone(), Some(1))
            .unwrap();
        let handler = FileIndexScanJobHandler {
            db: database.pool.clone(),
            jobs: jobs.clone(),
            data_dir: data_dir.clone(),
        };
        let first = handler
            .execute(JobContext::new(id.clone(), payload.clone(), json!({}), 1))
            .unwrap();
        assert_eq!(first, JobStep::Continue);
        let record = jobs.get(&id).unwrap().unwrap();
        let progress = record.progress.unwrap();
        assert_eq!((progress.current, progress.total), (1, 2));
        let second = handler
            .execute(JobContext::new(id, payload, record.checkpoint, 1))
            .unwrap();
        let JobStep::Complete(result) = second else {
            panic!("expected a complete scan")
        };
        let report: FileIndexReport = serde_json::from_value(result).unwrap();
        assert_eq!(
            (report.files_checked, report.indexed_paths_checked),
            (24, 2)
        );
        assert_eq!((report.unreferenced_count, report.missing_count), (23, 1));
        assert_eq!(report.unreferenced_samples.len(), 20);
        assert_eq!(report.missing_samples, [missing]);
        assert_eq!(fs::read(data_dir.join(kept)).unwrap(), b"keep");
        assert_eq!(
            fs::read_dir(data_dir.join("2025/01/31")).unwrap().count(),
            24
        );
    }
}
