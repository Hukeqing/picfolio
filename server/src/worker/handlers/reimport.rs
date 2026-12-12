use crate::common::response::KError;
use crate::service::item_service::ItemService;
use crate::service::item_service::ReimportUnsupportedStats;
use crate::service::job_service::JobService;
use crate::worker::{JobContext, JobHandler, JobStep};
use serde::{Deserialize, Serialize};

fn default_creator() -> i32 {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ReimportUnsupportedPayload {
    pub year: i32,
    pub month: Option<u32>,
    pub day: Option<u32>,
    #[serde(default = "default_creator")]
    pub creator: i32,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct ReimportUnsupportedCheckpoint {
    #[serde(default)]
    next_index: usize,
    #[serde(default)]
    processed: usize,
    total: Option<usize>,
    #[serde(default)]
    stats: Option<ReimportUnsupportedStats>,
}

fn decode_payload(value: serde_json::Value) -> Result<ReimportUnsupportedPayload, KError> {
    serde_json::from_value(value).map_err(KError::from)
}

pub struct ReimportJobHandler {
    pub jobs: JobService,
    pub item_service: ItemService,
}

impl JobHandler for ReimportJobHandler {
    fn kind(&self) -> &'static str {
        "reimport_unsupported"
    }

    fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
        let payload = decode_payload(context.payload.clone())?;
        let checkpoint: ReimportUnsupportedCheckpoint =
            serde_json::from_value(context.checkpoint.clone()).unwrap_or_default();
        let (stats, next, total, complete) = self.item_service.reimport_unsupported_files_batch(
            payload.year,
            payload.month,
            payload.day,
            payload.creator,
            checkpoint.next_index,
            context.batch_size,
            || {
                self.jobs
                    .is_cancel_requested(&context.job_id)
                    .unwrap_or(false)
            },
            || context.should_yield(),
        )?;
        let processed = checkpoint.processed.saturating_add(stats.scanned);
        let total = checkpoint.total.unwrap_or(total);
        let stats = ReimportUnsupportedStats::merge_batches(checkpoint.stats, stats);
        let next_checkpoint = serde_json::to_value(ReimportUnsupportedCheckpoint {
            next_index: next,
            processed,
            total: Some(total),
            stats: Some(stats.clone()),
        })?;
        self.jobs.update_checkpoint_claimed(
            &context.job_id,
            context.lease_id.as_deref(),
            &next_checkpoint,
            processed,
            total,
            None,
        )?;
        Ok(if complete {
            JobStep::Complete(serde_json::to_value(stats)?)
        } else {
            JobStep::Continue
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reimport_payload_defaults_and_legacy_checkpoint_are_compatible() {
        let payload = decode_payload(json!({"year": 2025})).unwrap();
        assert_eq!(payload.month, None);
        assert_eq!(payload.day, None);
        assert_eq!(payload.creator, 1);

        let checkpoint: ReimportUnsupportedCheckpoint =
            serde_json::from_value(json!({"next_index": 2, "processed": 4})).unwrap();
        assert_eq!(checkpoint.next_index, 2);
        assert_eq!(checkpoint.processed, 4);
        assert_eq!(checkpoint.total, None);
        assert!(checkpoint.stats.is_none());
    }

    #[test]
    fn reimport_payload_type_errors_are_bad_requests() {
        assert!(matches!(
            decode_payload(json!({"year": "2025"})),
            Err(KError::BadRequest(_))
        ));
    }
}
