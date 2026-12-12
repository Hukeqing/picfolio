use crate::common::response::KError;
use crate::import::eagle::import_eagle_batch;
use crate::service::item_service::ItemService;
use crate::service::item_tag_service::ItemTagService;
use crate::service::job_service::JobService;
use crate::service::tag_service::TagService;
use crate::worker::{JobContext, JobHandler, JobStep};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

fn default_creator() -> i32 {
    1
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct EagleImportPayload {
    pub root_dir: String,
    pub folder_prefix: Option<String>,
    #[serde(default)]
    pub skip_tag_import: bool,
    #[serde(default = "default_creator")]
    pub creator: i32,
}

#[derive(Debug, Default, Deserialize, Serialize)]
struct EagleImportCheckpoint {
    #[serde(default)]
    next_index: usize,
    #[serde(default)]
    stats: Option<crate::import::eagle::EagleImportStats>,
}

fn decode_payload(value: serde_json::Value) -> Result<EagleImportPayload, KError> {
    serde_json::from_value(value).map_err(KError::from)
}

pub struct EagleImportJobHandler {
    pub jobs: JobService,
    pub tag_service: TagService,
    pub item_service: ItemService,
    pub item_tag_service: ItemTagService,
}

impl JobHandler for EagleImportJobHandler {
    fn kind(&self) -> &'static str {
        "eagle_import"
    }

    fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
        let payload = decode_payload(context.payload.clone())?;
        let checkpoint: EagleImportCheckpoint =
            serde_json::from_value(context.checkpoint.clone()).unwrap_or_default();
        let root_dir = PathBuf::from(&payload.root_dir);
        let (stats, next, total, complete) = import_eagle_batch(
            &root_dir,
            payload.folder_prefix.as_deref(),
            payload.skip_tag_import,
            &self.tag_service,
            &self.item_service,
            &self.item_tag_service,
            payload.creator,
            checkpoint.next_index,
            context.batch_size,
            || {
                self.jobs
                    .is_cancel_requested(&context.job_id)
                    .unwrap_or(false)
            },
            || context.should_yield(),
            None,
        )?;
        let stats = crate::import::eagle::EagleImportStats::merge_batches(checkpoint.stats, stats);
        let next_checkpoint = serde_json::to_value(EagleImportCheckpoint {
            next_index: next,
            stats: Some(stats.clone()),
        })?;
        self.jobs.update_checkpoint_claimed(
            &context.job_id,
            context.lease_id.as_deref(),
            &next_checkpoint,
            next,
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
    fn eagle_payload_defaults_and_legacy_checkpoint_are_compatible() {
        let payload = decode_payload(json!({"root_dir": "/library"})).unwrap();
        assert_eq!(payload.root_dir, "/library");
        assert_eq!(payload.folder_prefix, None);
        assert!(!payload.skip_tag_import);
        assert_eq!(payload.creator, 1);

        let checkpoint: EagleImportCheckpoint =
            serde_json::from_value(json!({"next_index": 3})).unwrap();
        assert_eq!(checkpoint.next_index, 3);
        assert!(checkpoint.stats.is_none());
    }

    #[test]
    fn eagle_payload_type_errors_are_bad_requests() {
        assert!(matches!(
            decode_payload(json!({"root_dir": 42})),
            Err(KError::BadRequest(_))
        ));
    }
}
