use crate::common::response::KError;
use crate::service::item_service::ItemService;
use crate::service::job_service::JobService;
use crate::worker::{JobContext, JobHandler, JobStep};
use chrono::Utc;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MAX_SNAPSHOT_ITEM_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, Deserialize, Serialize)]
struct SnapshotFailure {
    item_id: i32,
    #[serde(default)]
    attempts: u32,
    #[serde(default)]
    error: String,
    #[serde(default)]
    abandoned: bool,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct SnapshotCheckpoint {
    #[serde(default)]
    last_item_id: i32,
    #[serde(default)]
    processed: usize,
    #[serde(default)]
    total: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    failures: Vec<SnapshotFailure>,
}

pub struct SnapshotJobHandler {
    pub jobs: JobService,
    pub item_service: ItemService,
}

impl JobHandler for SnapshotJobHandler {
    fn kind(&self) -> &'static str {
        "generate_missing_snapshots"
    }

    fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
        let batch_started_at = std::time::Instant::now();
        let checkpoint: SnapshotCheckpoint =
            serde_json::from_value(context.checkpoint.clone()).unwrap_or_default();
        let last_item_id = checkpoint.last_item_id;
        let candidates = self
            .item_service
            .list_snapshot_candidates(last_item_id, context.batch_size)?;
        let batch = &candidates[..candidates.len().min(context.batch_size)];
        log::info!(
            "snapshot batch started job_id={} last_item_id={} batch_size={}",
            context.job_id,
            last_item_id,
            batch.len()
        );
        let mut processed = Vec::with_capacity(batch.len());
        let mut failures = checkpoint
            .failures
            .into_iter()
            .map(|failure| (failure.item_id, failure))
            .collect::<BTreeMap<_, _>>();
        for (id, file_path) in batch {
            if context.should_yield() {
                break;
            }
            if self
                .jobs
                .is_cancel_requested(&context.job_id)
                .unwrap_or(false)
            {
                return Ok(JobStep::Cancel);
            }
            if self.item_service.snapshot_exists(file_path) && !failures.contains_key(id) {
                failures.remove(id);
                processed.push(*id);
                continue;
            }
            if failures.get(id).is_some_and(|failure| {
                failure.abandoned || failure.attempts >= MAX_SNAPSHOT_ITEM_ATTEMPTS
            }) {
                processed.push(*id);
                continue;
            }
            if let Err(error) = self.item_service.generate_item_derivatives(*id) {
                let entry = failures.entry(*id).or_insert_with(|| SnapshotFailure {
                    item_id: *id,
                    attempts: 0,
                    error: String::new(),
                    abandoned: false,
                });
                entry.attempts = entry.attempts.saturating_add(1);
                entry.error = error.to_string();
                entry.abandoned = entry.attempts >= MAX_SNAPSHOT_ITEM_ATTEMPTS;
                log::warn!(
                    "Skip snapshot generation for item {} attempt={} abandoned={}: {}",
                    id,
                    entry.attempts,
                    entry.abandoned,
                    error
                );
            } else {
                failures.remove(id);
            }
            processed.push(*id);
        }
        let failure_values = failures.into_values().collect::<Vec<_>>();
        let failure_count = failure_values.len();
        // A periodic job is resumed batch by batch. Persist its scan counters so
        // each update reports progress across the whole current scan, not just
        // the most recently claimed batch.
        let processed_total = checkpoint.processed.saturating_add(processed.len());
        let total = checkpoint
            .total
            .max(checkpoint.processed.saturating_add(candidates.len()));
        let retry_cursor = failure_values
            .iter()
            .filter(|failure| !failure.abandoned)
            .map(|failure| failure.item_id.saturating_sub(1))
            .min()
            .unwrap_or_else(|| processed.last().copied().unwrap_or(last_item_id));
        let next_checkpoint = SnapshotCheckpoint {
            last_item_id: retry_cursor,
            processed: processed_total,
            total,
            failures: failure_values,
        };
        let message = if failure_count == 0 {
            Some(format!("本轮已扫描 {processed_total} / {total} 个项目"))
        } else {
            Some(format!("{} item(s) skipped", failure_count))
        };
        let checkpoint_saved = self.jobs.update_checkpoint_claimed(
            &context.job_id,
            context.lease_id.as_deref(),
            &serde_json::to_value(&next_checkpoint)?,
            processed_total,
            total,
            message.as_deref(),
        )?;
        log::info!(
            "snapshot batch finished job_id={} processed={} failures={} next_item_id={} elapsed_ms={}",
            context.job_id,
            processed.len(),
            failure_count,
            processed.last().copied().unwrap_or(last_item_id),
            batch_started_at.elapsed().as_millis()
        );
        if !checkpoint_saved {
            return Err(KError::BadRequest(
                "Job lease expired before checkpoint save".into(),
            ));
        }
        if context.schedule_interval_seconds == 0 {
            return Err(KError::BadRequest(
                "generate_missing_snapshots requires schedule_interval_seconds".into(),
            ));
        }
        Ok(JobStep::Reschedule(
            Utc::now().timestamp() + context.schedule_interval_seconds as i64,
        ))
    }
}
