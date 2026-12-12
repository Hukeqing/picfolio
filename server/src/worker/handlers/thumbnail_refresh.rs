use crate::common::response::KError;
use crate::service::item_service::{ItemService, SnapshotRefreshScope};
use crate::service::job_service::JobService;
use crate::worker::{JobContext, JobHandler, JobStep};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Deserialize, Serialize)]
struct ThumbnailRefreshFailure {
    item_id: i64,
    #[serde(default)]
    attempts: u32,
    #[serde(default)]
    error: String,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct ThumbnailRefreshCheckpoint {
    #[serde(default)]
    last_item_id: i64,
    #[serde(default)]
    processed: usize,
    #[serde(default)]
    total: Option<usize>,
    #[serde(default)]
    refreshed: usize,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    failures: Vec<ThumbnailRefreshFailure>,
}

pub struct ThumbnailRefreshJobHandler {
    pub jobs: JobService,
    pub item_service: ItemService,
}

impl ThumbnailRefreshJobHandler {
    fn save_checkpoint(
        &self,
        context: &JobContext,
        checkpoint: &ThumbnailRefreshCheckpoint,
    ) -> Result<(), KError> {
        let total = checkpoint.total.unwrap_or_default();
        let message = if checkpoint.failures.is_empty() {
            None
        } else {
            Some(format!("{} 张图片等待重试", checkpoint.failures.len()))
        };
        let saved = self.jobs.update_checkpoint_claimed(
            &context.job_id,
            context.lease_id.as_deref(),
            &serde_json::to_value(checkpoint)?,
            checkpoint.processed,
            total,
            message.as_deref(),
        )?;
        if !saved {
            return Err(KError::BadRequest(
                "Job lease expired before checkpoint save".into(),
            ));
        }
        Ok(())
    }

    fn record_failure(
        failures: &mut BTreeMap<i64, ThumbnailRefreshFailure>,
        item_id: i64,
        error: KError,
    ) {
        let entry = failures
            .entry(item_id)
            .or_insert_with(|| ThumbnailRefreshFailure {
                item_id,
                attempts: 0,
                error: String::new(),
            });
        entry.attempts = entry.attempts.saturating_add(1);
        entry.error = error.to_string();
    }
}

impl JobHandler for ThumbnailRefreshJobHandler {
    fn kind(&self) -> &'static str {
        "refresh_thumbnails"
    }

    fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
        let scope: SnapshotRefreshScope = serde_json::from_value(context.payload.clone())?;
        let mut checkpoint: ThumbnailRefreshCheckpoint =
            serde_json::from_value(context.checkpoint.clone()).unwrap_or_default();
        if checkpoint.total.is_none() {
            checkpoint.total = Some(
                self.item_service
                    .count_snapshot_refresh_candidates(&scope)?,
            );
        }

        let mut failures = checkpoint
            .failures
            .into_iter()
            .map(|failure| (failure.item_id, failure))
            .collect::<BTreeMap<_, _>>();
        let mut remaining_capacity = context.batch_size;

        // A user-triggered retry preserves the checkpoint. Retry its failed
        // items before moving the scan cursor further, so failures can never
        // be forgotten behind a completed cursor.
        let retry_ids = failures
            .keys()
            .copied()
            .take(remaining_capacity)
            .collect::<Vec<_>>();
        for item_id in retry_ids {
            if context.should_yield() {
                checkpoint.failures = failures.into_values().collect();
                self.save_checkpoint(&context, &checkpoint)?;
                return Ok(JobStep::Continue);
            }
            if self
                .jobs
                .is_cancel_requested(&context.job_id)
                .unwrap_or(false)
            {
                return Ok(JobStep::Cancel);
            }

            remaining_capacity = remaining_capacity.saturating_sub(1);
            match self.item_service.refresh_item_derivatives(item_id) {
                Ok(()) => {
                    failures.remove(&item_id);
                    checkpoint.refreshed = checkpoint.refreshed.saturating_add(1);
                }
                Err(error) => Self::record_failure(&mut failures, item_id, error),
            }
        }

        if remaining_capacity == 0 {
            checkpoint.failures = failures.into_values().collect();
            self.save_checkpoint(&context, &checkpoint)?;
            return Ok(JobStep::Continue);
        }

        let candidates = self.item_service.list_snapshot_refresh_candidates(
            &scope,
            checkpoint.last_item_id,
            remaining_capacity,
        )?;
        let mut scanned = 0usize;
        for item_id in candidates.iter().copied() {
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

            checkpoint.last_item_id = item_id;
            checkpoint.processed = checkpoint.processed.saturating_add(1);
            scanned = scanned.saturating_add(1);
            match self.item_service.refresh_item_derivatives(item_id) {
                Ok(()) => {
                    failures.remove(&item_id);
                    checkpoint.refreshed = checkpoint.refreshed.saturating_add(1);
                }
                Err(error) => Self::record_failure(&mut failures, item_id, error),
            }
        }

        checkpoint.failures = failures.into_values().collect();
        self.save_checkpoint(&context, &checkpoint)?;

        if scanned < candidates.len() || candidates.len() == remaining_capacity {
            return Ok(JobStep::Continue);
        }
        if !checkpoint.failures.is_empty() {
            return Err(KError::BadRequest(format!(
                "{} 张图片重刷失败；请在任务记录中重试",
                checkpoint.failures.len()
            )));
        }

        Ok(JobStep::Complete(json!({
            "total": checkpoint.total.unwrap_or_default(),
            "refreshed": checkpoint.refreshed,
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checkpoint_keeps_failed_items_for_a_later_manual_retry() {
        let checkpoint: ThumbnailRefreshCheckpoint = serde_json::from_value(serde_json::json!({
            "last_item_id": 12,
            "processed": 12,
            "total": 15,
            "refreshed": 11,
            "failures": [{"item_id": 9, "attempts": 1, "error": "missing file"}]
        }))
        .unwrap();
        assert_eq!(checkpoint.last_item_id, 12);
        assert_eq!(checkpoint.total, Some(15));
        assert_eq!(checkpoint.failures[0].item_id, 9);
    }
}
