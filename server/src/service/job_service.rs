use crate::common::response::KError;
use crate::db::DbPool;
use chrono::Utc;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;
use uuid::Uuid;

const SIMILARITY_BATCH: usize = 8;
const SIMILARITY_BUDGET_SECONDS: u64 = 5;
const SIMILARITY_INTERVAL_SECONDS: u64 = 300;
const STALE_TIMEOUT_SECONDS: i64 = 60;
const MIN_IDLE_POLL_SECONDS: u64 = 30;
const MAX_IDLE_POLL_SECONDS: u64 = 3600;
const BACKGROUND_JOB_KINDS: [&str; 4] = [
    "generate_missing_snapshots",
    "crawler",
    "dispatch_events",
    "similarity",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobCategory {
    Background,
    OneOff,
}

impl JobCategory {
    fn for_kind(kind: &str) -> Self {
        if BACKGROUND_JOB_KINDS.contains(&kind) {
            Self::Background
        } else {
            Self::OneOff
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Retrying,
    Succeeded,
    Failed,
    CancelRequested,
    Cancelled,
}

impl JobStatus {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Retrying => "retrying",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::CancelRequested => "cancel_requested",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct JobProgress {
    pub current: usize,
    pub total: usize,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JobRecord {
    pub id: String,
    pub kind: String,
    pub category: JobCategory,
    pub status: String,
    pub paused: bool,
    pub trigger_type: String,
    pub params: Value,
    pub execution_config: Value,
    pub progress: Option<JobProgress>,
    pub checkpoint: Value,
    pub result: Option<Value>,
    pub error: Option<String>,
    pub retry_count: i32,
    pub created_at: i64,
    pub started_at: Option<i64>,
    pub finished_at: Option<i64>,
    pub scheduled_at: Option<i64>,
    pub heartbeat_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct JobPage {
    pub items: Vec<JobRecord>,
    pub page: u32,
    pub page_size: u32,
    pub total: u64,
}

#[derive(Clone)]
pub struct JobService {
    db: DbPool,
    wake_signal: Arc<JobWakeSignal>,
    defaults: Arc<Mutex<HashMap<String, Value>>>,
}

struct JobWakeSignal {
    generation: Mutex<u64>,
    condvar: Condvar,
}

impl JobService {
    pub fn new(db: DbPool) -> Self {
        Self {
            db,
            defaults: Arc::new(Mutex::new(HashMap::new())),
            wake_signal: Arc::new(JobWakeSignal {
                generation: Mutex::new(0),
                condvar: Condvar::new(),
            }),
        }
    }

    pub(crate) fn wake_token(&self) -> u64 {
        *self
            .wake_signal
            .generation
            .lock()
            .unwrap_or_else(|error| error.into_inner())
    }

    fn notify_workers(&self) {
        let mut generation = self
            .wake_signal
            .generation
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        *generation = generation.wrapping_add(1);
        self.wake_signal.condvar.notify_all();
    }

    pub fn wake_workers(&self) {
        self.notify_workers();
    }

    pub(crate) fn wait_for_work_since(&self, token: u64, delay: Duration) {
        let generation = self
            .wake_signal
            .generation
            .lock()
            .unwrap_or_else(|error| error.into_inner());
        if *generation != token {
            return;
        }
        let _ = self
            .wake_signal
            .condvar
            .wait_timeout_while(generation, delay, |generation| *generation == token);
    }

    pub fn initialize_execution_configs(
        &self,
        config: &crate::common::env::AppConfig,
    ) -> Result<(), KError> {
        let mut defaults = self.defaults.lock().unwrap();
        for kind in [
            "crawler",
            "dispatch_events",
            "generate_missing_snapshots",
            "similarity",
            "eagle_import",
            "reimport_unsupported",
            "refresh_thumbnails",
        ] {
            let override_config = config.jobs.kinds.get(kind);
            let batch = override_config
                .and_then(|v| v.batch_size)
                .unwrap_or(if kind == "dispatch_events" {
                    32
                } else if kind == "similarity" {
                    config.jobs.batch_size.min(SIMILARITY_BATCH)
                } else {
                    config.jobs.batch_size
                })
                .clamp(1, 100);
            let seconds = override_config
                .and_then(|v| v.max_batch_seconds)
                .unwrap_or(if kind == "crawler" {
                    60
                } else if kind == "dispatch_events" {
                    5
                } else if kind == "similarity" {
                    config.jobs.max_batch_seconds.min(SIMILARITY_BUDGET_SECONDS)
                } else {
                    config.jobs.max_batch_seconds
                })
                .clamp(1, 600);
            let mut value = serde_json::json!({"batch_size": batch, "max_batch_seconds": seconds});
            if kind == "dispatch_events" {
                value["telegram_pacing"] =
                    serde_json::to_value(crate::common::env::TelegramPacingConfig::default())?;
            }
            if kind == "crawler" {
                value["crawler"] = serde_json::to_value(&config.crawler)?;
            }
            if matches!(kind, "generate_missing_snapshots" | "similarity") {
                value["schedule_interval_seconds"] = serde_json::json!(
                    override_config
                        .and_then(|v| v.schedule_interval_seconds)
                        .unwrap_or(if kind == "similarity" {
                            SIMILARITY_INTERVAL_SECONDS
                        } else {
                            600
                        })
                );
            }
            defaults.insert(kind.into(), value);
        }
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let mut stmt = conn
            .prepare("SELECT id, kind FROM jobs WHERE execution_config IS NULL")
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let rows = stmt
            .query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))
            .map_err(|e| KError::InternalServerError(e.to_string()))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        drop(stmt);
        for (id, kind) in rows {
            let v = defaults
                .get(&kind)
                .cloned()
                .unwrap_or_else(|| self_default(&kind));
            conn.execute(
                "UPDATE jobs SET execution_config=?1 WHERE id=?2 AND execution_config IS NULL",
                params![v.to_string(), id],
            )
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        }
        Ok(())
    }

    fn default_for(&self, kind: &str) -> Value {
        self.defaults
            .lock()
            .unwrap()
            .get(kind)
            .cloned()
            .unwrap_or_else(|| self_default(kind))
    }

    pub fn set_execution_config(&self, id: &str, mut value: Value) -> Result<JobRecord, KError> {
        let job = self
            .get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))?;
        validate_execution(&job.kind, &value)?;
        if job.kind == "crawler" {
            let cfg: crate::common::env::CrawlerConfig =
                serde_json::from_value(value["crawler"].clone())?;
            value["crawler"] = serde_json::to_value(cfg)?;
        }
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        conn.execute(
            "UPDATE jobs SET execution_config=?1 WHERE id=?2",
            params![value.to_string(), id],
        )
        .map_err(|e| KError::InternalServerError(e.to_string()))?;
        drop(conn);
        self.get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))
    }

    pub fn create(
        &self,
        kind: &str,
        trigger_type: &str,
        payload: Value,
        created_by: Option<i32>,
    ) -> Result<String, KError> {
        let id = Uuid::new_v4().to_string();
        let created_at = Utc::now().timestamp();
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let max_retries = match kind {
            "generate_snapshot" | "generate_missing_snapshots" => 3,
            "download_image" => 5,
            _ => 0,
        };
        let execution = self.default_for(kind);
        conn.execute(
            "INSERT INTO jobs (id, kind, status, trigger_type, payload, max_retries, created_by, created_at, execution_config) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![id, kind, JobStatus::Queued.as_str(), trigger_type, payload.to_string(), max_retries, created_by, created_at, execution.to_string()],
        )
        .map_err(|e| KError::InternalServerError(format!("Create job failed: {}", e)))?;
        log::info!(
            "job created job_id={} kind={} trigger_type={} max_retries={}",
            id,
            kind,
            trigger_type,
            max_retries
        );
        self.notify_workers();
        Ok(id)
    }

    #[cfg(test)]
    pub fn has_active_kind(&self, kind: &str) -> Result<bool, KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE kind = ?1 AND status IN ('queued', 'running', 'retrying', 'cancel_requested'))",
            params![kind],
            |row| row.get(0),
        ).map_err(|e| KError::InternalServerError(format!("Check active jobs failed: {}", e)))
    }

    pub fn ensure_periodic_snapshot_jobs(&self) -> Result<(), KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {e}")))?;
        conn.execute("INSERT OR IGNORE INTO jobs(id,kind,status,trigger_type,payload,max_retries,scheduled_at,created_at) VALUES('periodic-snapshot-0','generate_missing_snapshots','queued','periodic','{}',3,?1,?1)", [Utc::now().timestamp()])
            .map_err(|e| KError::InternalServerError(format!("Create periodic snapshot job failed: {e}")))?;
        Ok(())
    }

    pub fn list_page(
        &self,
        status: Option<&str>,
        kind: Option<&str>,
        category: Option<JobCategory>,
        page: u32,
        page_size: u32,
    ) -> Result<JobPage, KError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let total: u64 = conn.query_row(
            "SELECT COUNT(*) FROM jobs WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR kind = ?2) AND (?3 IS NULL OR (kind IN (?4, ?5, 'dispatch_events','similarity')) = ?3)",
            params![status, kind, category.map(|value| value == JobCategory::Background), BACKGROUND_JOB_KINDS[0], BACKGROUND_JOB_KINDS[1]],
            |row| row.get(0),
        ).map_err(|e| KError::InternalServerError(format!("Count jobs failed: {}", e)))?;
        let offset = (page - 1) as i64 * page_size as i64;
        let mut stmt = conn.prepare(
            "SELECT id, kind, status, trigger_type, payload, progress_current, progress_total, progress_message, checkpoint, result, error, retry_count, created_at, started_at, finished_at, scheduled_at, heartbeat_at, paused, execution_config FROM jobs WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR kind = ?2) AND (?3 IS NULL OR (kind IN (?4, ?5, 'dispatch_events','similarity')) = ?3) ORDER BY created_at DESC, id DESC LIMIT ?6 OFFSET ?7"
        ).map_err(|e| KError::InternalServerError(format!("List jobs failed: {}", e)))?;
        let rows = stmt
            .query_map(
                params![
                    status,
                    kind,
                    category.map(|value| value == JobCategory::Background),
                    BACKGROUND_JOB_KINDS[0],
                    BACKGROUND_JOB_KINDS[1],
                    page_size,
                    offset
                ],
                Self::from_row,
            )
            .map_err(|e| KError::InternalServerError(format!("List jobs failed: {}", e)))?;
        let items = rows
            .map(|row| {
                row.map_err(|e| KError::InternalServerError(format!("Read job failed: {}", e)))
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(JobPage {
            items,
            page,
            page_size,
            total,
        })
    }

    pub fn get(&self, id: &str) -> Result<Option<JobRecord>, KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let mut stmt = conn
            .prepare("SELECT id, kind, status, trigger_type, payload, progress_current, progress_total, progress_message, checkpoint, result, error, retry_count, created_at, started_at, finished_at, scheduled_at, heartbeat_at, paused, execution_config FROM jobs WHERE id = ?1")
            .map_err(|e| KError::InternalServerError(format!("Get job failed: {}", e)))?;
        stmt.query_row(params![id], Self::from_row)
            .optional()
            .map_err(|e| KError::InternalServerError(format!("Get job failed: {}", e)))
    }

    pub fn update_checkpoint(
        &self,
        id: &str,
        checkpoint: &Value,
        current: usize,
        total: usize,
        message: Option<&str>,
    ) -> Result<(), KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn
            .execute(
                "UPDATE jobs SET checkpoint = ?1, progress_current = ?2, progress_total = ?3, progress_message = ?4, heartbeat_at = ?5 WHERE id = ?6 AND status IN ('queued', 'running', 'retrying')",
                params![checkpoint.to_string(), current as i64, total as i64, message, Utc::now().timestamp(), id],
            )
            .map_err(|e| KError::InternalServerError(format!("Update job checkpoint failed: {}", e)))?;
        if changed == 0 {
            return Err(KError::BadRequest("Job is not active".into()));
        }
        Ok(())
    }

    pub fn update_checkpoint_claimed(
        &self,
        id: &str,
        lease_id: Option<&str>,
        checkpoint: &Value,
        current: usize,
        total: usize,
        message: Option<&str>,
    ) -> Result<bool, KError> {
        let Some(lease_id) = lease_id else {
            self.update_checkpoint(id, checkpoint, current, total, message)?;
            return Ok(true);
        };
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn.execute(
            "UPDATE jobs SET checkpoint = ?1, progress_current = ?2, progress_total = ?3, progress_message = ?4, heartbeat_at = ?5 WHERE id = ?6 AND status = 'running' AND worker_id = ?7",
            params![checkpoint.to_string(), current as i64, total as i64, message, Utc::now().timestamp(), id, lease_id],
        ).map_err(|e| KError::InternalServerError(format!("Update job checkpoint failed: {}", e)))?;
        Ok(changed == 1)
    }

    pub fn claim_next(
        &self,
        worker_id: &str,
    ) -> Result<Option<(String, String, Value, Value)>, KError> {
        let mut conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(format!("Claim job failed: {}", e)))?;
        let candidate: Option<(String, String, String, String)> = tx
            .query_row(
                "SELECT id, kind, payload, checkpoint FROM jobs WHERE paused = 0 AND status IN ('queued', 'retrying') AND (scheduled_at IS NULL OR scheduled_at <= ?1) ORDER BY priority DESC, created_at LIMIT 1",
                params![Utc::now().timestamp()],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )
            .optional()
            .map_err(|e| KError::InternalServerError(format!("Claim job failed: {}", e)))?;
        let Some((id, kind, payload, checkpoint)) = candidate else {
            return Ok(None);
        };
        tx.execute(
            "UPDATE jobs SET status = 'running', worker_id = ?1, started_at = COALESCE(started_at, ?2), heartbeat_at = ?2, scheduled_at = CASE WHEN kind = 'crawler' THEN NULL ELSE scheduled_at END WHERE id = ?3 AND paused = 0 AND status IN ('queued', 'retrying')",
            params![worker_id, Utc::now().timestamp(), id],
        )
        .map_err(|e| KError::InternalServerError(format!("Claim job failed: {}", e)))?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Claim job failed: {}", e)))?;
        Ok(Some((
            id,
            kind,
            serde_json::from_str(&payload).unwrap_or(Value::Object(Default::default())),
            serde_json::from_str(&checkpoint).unwrap_or(Value::Object(Default::default())),
        )))
    }

    pub fn complete(&self, id: &str, result: Value) -> Result<(), KError> {
        self.update_terminal(id, "succeeded", Some(result.to_string()), None)
    }

    pub(crate) fn complete_claimed(
        &self,
        id: &str,
        lease_id: Option<&str>,
        result: Value,
    ) -> Result<bool, KError> {
        if lease_id.is_none() {
            self.complete(id, result)?;
            return Ok(true);
        }
        self.update_terminal_claimed(id, lease_id, "succeeded", Some(result.to_string()), None)
    }

    pub fn fail(&self, id: &str, error: String) -> Result<(), KError> {
        self.update_terminal(id, "failed", None, Some(error))
    }

    fn require_unpaused(&self, id: &str) -> Result<(), KError> {
        if self.get(id)?.is_some_and(|record| record.paused) {
            return Err(KError::Conflict("任务已暂停，请先恢复任务".into()));
        }
        Ok(())
    }

    pub fn set_paused(&self, id: &str, paused: bool) -> Result<JobRecord, KError> {
        let mut conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let record: Option<(String, String)> = tx
            .query_row("SELECT kind, status FROM jobs WHERE id = ?1", [id], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .optional()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let (kind, status) = record.ok_or_else(|| KError::NotFound("Job not found".into()))?;
        if JobCategory::for_kind(&kind) != JobCategory::Background {
            return Err(KError::BadRequest("只有后台周期任务支持暂停和恢复".into()));
        }
        if !["queued", "running", "retrying", "failed"].contains(&status.as_str()) {
            return Err(KError::Conflict("当前任务状态不支持暂停和恢复".into()));
        }
        // Keep the worker lease and checkpoint: an in-flight batch may finish normally.
        tx.execute(
            "UPDATE jobs SET scheduled_at = CASE WHEN paused = 1 AND ?1 = 0 AND status IN ('queued', 'retrying') THEN ?2 ELSE scheduled_at END, paused = ?1 WHERE id = ?3",
            params![paused, Utc::now().timestamp(), id]
        ).map_err(|e| KError::InternalServerError(e.to_string()))?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        drop(conn);
        log::info!(
            "job pause changed job_id={} kind={} paused={}",
            id,
            kind,
            paused
        );
        self.notify_workers();
        self.get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))
    }

    pub fn retry_failed(&self, id: &str) -> Result<JobRecord, KError> {
        self.require_unpaused(id)?;
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn
            .execute(
                "UPDATE jobs SET status = 'queued', worker_id = NULL, heartbeat_at = NULL, scheduled_at = ?1, result = NULL, error = NULL, retry_count = 0, finished_at = NULL WHERE id = ?2 AND paused = 0 AND status = 'failed'",
                params![Utc::now().timestamp(), id],
            )
            .map_err(|e| KError::InternalServerError(format!("Retry failed job failed: {}", e)))?;
        if changed == 0 {
            let status: Option<String> = conn
                .query_row(
                    "SELECT status FROM jobs WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| {
                    KError::InternalServerError(format!("Read job status failed: {}", e))
                })?;
            return match status {
                None => Err(KError::NotFound("Job not found".into())),
                Some(status) => Err(KError::BadRequest(format!(
                    "Only failed jobs can be retried; current status is {}",
                    status
                ))),
            };
        }
        log::info!("job manually retried job_id={}", id);
        drop(conn);
        self.notify_workers();
        self.get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))
    }

    pub fn run_now(&self, id: &str) -> Result<JobRecord, KError> {
        self.require_unpaused(id)?;
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn
            .execute(
                "UPDATE jobs SET scheduled_at = ?1, worker_id = NULL, heartbeat_at = NULL WHERE id = ?2 AND paused = 0 AND status IN ('queued', 'retrying')",
                params![Utc::now().timestamp(), id],
            )
            .map_err(|e| KError::InternalServerError(format!("Run job now failed: {}", e)))?;
        if changed == 0 {
            let status: Option<String> = conn
                .query_row(
                    "SELECT status FROM jobs WHERE id = ?1",
                    params![id],
                    |row| row.get(0),
                )
                .optional()
                .map_err(|e| {
                    KError::InternalServerError(format!("Read job status failed: {}", e))
                })?;
            return match status {
                None => Err(KError::NotFound("Job not found".into())),
                Some(status) => Err(KError::BadRequest(format!(
                    "Only queued or retrying jobs can run now; current status is {}",
                    status
                ))),
            };
        }
        drop(conn);
        self.notify_workers();
        self.get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))
    }

    pub(crate) fn fail_claimed(
        &self,
        id: &str,
        lease_id: Option<&str>,
        error: String,
    ) -> Result<bool, KError> {
        self.update_terminal_claimed(id, lease_id, "failed", None, Some(error))
    }

    pub fn retry(&self, id: &str, error: String) -> Result<(), KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let (retry_count, max_retries): (i32, i32) = conn
            .query_row(
                "SELECT retry_count, max_retries FROM jobs WHERE id = ?1",
                params![id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(|e| KError::InternalServerError(format!("Read retry policy failed: {}", e)))?;
        if retry_count >= max_retries {
            return self.fail(id, error);
        }
        conn.execute("UPDATE jobs SET status = 'retrying', error = ?1, retry_count = retry_count + 1, scheduled_at = ?2 WHERE id = ?3 AND status = 'running'", params![error, Utc::now().timestamp() + 5, id])
            .map_err(|e| KError::InternalServerError(format!("Retry job failed: {}", e)))?;
        self.notify_workers();
        Ok(())
    }

    pub(crate) fn retry_claimed(
        &self,
        id: &str,
        lease_id: Option<&str>,
        error: String,
    ) -> Result<bool, KError> {
        let Some(lease_id) = lease_id else {
            self.retry(id, error)?;
            return Ok(true);
        };
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let (retry_count, max_retries): (i32, i32) = conn
            .query_row(
                "SELECT retry_count, max_retries FROM jobs WHERE id = ?1 AND status = 'running' AND worker_id = ?2",
                params![id, lease_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(|e| KError::InternalServerError(format!("Read retry policy failed: {}", e)))?
            .unwrap_or((-1, 0));
        if retry_count < 0 {
            return Ok(false);
        }
        if retry_count >= max_retries {
            return self.fail_claimed(id, Some(lease_id), error);
        }
        let changed = conn.execute(
            "UPDATE jobs SET status = 'retrying', error = ?1, retry_count = retry_count + 1, scheduled_at = ?2 WHERE id = ?3 AND status = 'running' AND worker_id = ?4",
            params![error, Utc::now().timestamp() + 5, id, lease_id],
        ).map_err(|e| KError::InternalServerError(format!("Retry job failed: {}", e)))?;
        if changed == 1 {
            log::warn!(
                "job retry scheduled job_id={} retry_count={}",
                id,
                retry_count + 1
            );
            self.notify_workers();
        }
        Ok(changed == 1)
    }

    pub fn cancelled(&self, id: &str) -> Result<(), KError> {
        self.update_terminal(id, "cancelled", None, None)
    }

    pub(crate) fn cancelled_claimed(
        &self,
        id: &str,
        lease_id: Option<&str>,
    ) -> Result<bool, KError> {
        if lease_id.is_none() {
            self.cancelled(id)?;
            return Ok(true);
        }
        self.update_terminal_claimed(id, lease_id, "cancelled", None, None)
    }

    fn update_terminal(
        &self,
        id: &str,
        status: &str,
        result: Option<String>,
        error: Option<String>,
    ) -> Result<(), KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        conn.execute("UPDATE jobs SET status = ?1, result = ?2, error = ?3, finished_at = ?4, heartbeat_at = ?4 WHERE id = ?5 AND status IN ('running', 'cancel_requested', 'retrying')", params![status, result, error, Utc::now().timestamp(), id])
            .map_err(|e| KError::InternalServerError(format!("Finish job failed: {}", e)))?;
        Ok(())
    }

    fn update_terminal_claimed(
        &self,
        id: &str,
        lease_id: Option<&str>,
        status: &str,
        result: Option<String>,
        error: Option<String>,
    ) -> Result<bool, KError> {
        let Some(lease_id) = lease_id else {
            self.update_terminal(id, status, result, error)?;
            return Ok(true);
        };
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn.execute(
            "UPDATE jobs SET status = ?1, result = ?2, error = ?3, finished_at = ?4, heartbeat_at = ?4 WHERE id = ?5 AND status IN ('running', 'cancel_requested', 'retrying') AND worker_id = ?6",
            params![status, result, error, Utc::now().timestamp(), id, lease_id],
        ).map_err(|e| KError::InternalServerError(format!("Finish job failed: {}", e)))?;
        Ok(changed == 1)
    }

    pub fn requeue(&self, id: &str, scheduled_at: Option<i64>) -> Result<(), KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        conn.execute(
            "UPDATE jobs SET status = 'queued', scheduled_at = CASE WHEN kind = 'dispatch_events' THEN MIN(COALESCE((SELECT (MIN(next_attempt_at)+999)/1000 FROM internal_events WHERE status IN ('pending','retrying','waiting')), CAST(strftime('%s','now') AS INTEGER)+60), CAST(strftime('%s','now') AS INTEGER)+60) WHEN kind = 'crawler' AND scheduled_at IS NOT NULL AND ?1 IS NOT NULL THEN MIN(scheduled_at, ?1) WHEN kind = 'crawler' AND scheduled_at IS NOT NULL THEN scheduled_at ELSE ?1 END, worker_id = NULL, heartbeat_at = NULL, error = NULL, retry_count = 0 WHERE id = ?2 AND status IN ('running', 'retrying')",
            params![scheduled_at, id],
        )
        .map_err(|e| KError::InternalServerError(format!("Requeue job failed: {}", e)))?;
        self.notify_workers();
        Ok(())
    }

    pub(crate) fn requeue_claimed(
        &self,
        id: &str,
        lease_id: Option<&str>,
        scheduled_at: Option<i64>,
    ) -> Result<bool, KError> {
        let Some(lease_id) = lease_id else {
            self.requeue(id, scheduled_at)?;
            return Ok(true);
        };
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn.execute(
            "UPDATE jobs SET status = 'queued', scheduled_at = CASE WHEN kind = 'dispatch_events' THEN MIN(COALESCE((SELECT (MIN(next_attempt_at)+999)/1000 FROM internal_events WHERE status IN ('pending','retrying','waiting')), CAST(strftime('%s','now') AS INTEGER)+60), CAST(strftime('%s','now') AS INTEGER)+60) WHEN kind = 'crawler' AND scheduled_at IS NOT NULL AND ?1 IS NOT NULL THEN MIN(scheduled_at, ?1) WHEN kind = 'crawler' AND scheduled_at IS NOT NULL THEN scheduled_at ELSE ?1 END, worker_id = NULL, heartbeat_at = NULL, error = NULL, retry_count = 0 WHERE id = ?2 AND status IN ('running', 'retrying') AND worker_id = ?3",
            params![scheduled_at, id, lease_id],
        ).map_err(|e| KError::InternalServerError(format!("Requeue job failed: {}", e)))?;
        if changed == 1 {
            self.notify_workers();
        }
        Ok(changed == 1)
    }

    fn is_cancellable_kind(kind: &str) -> bool {
        JobCategory::for_kind(kind) != JobCategory::Background
    }

    pub fn request_cancel(&self, id: &str) -> Result<JobRecord, KError> {
        let record = self
            .get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))?;
        if !Self::is_cancellable_kind(&record.kind) {
            return Err(KError::BadRequest("Job cannot be cancelled".into()));
        }
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn
            .execute("UPDATE jobs SET status = CASE WHEN status = 'queued' THEN 'cancelled' WHEN status IN ('running', 'retrying') THEN 'cancel_requested' ELSE status END, finished_at = CASE WHEN status = 'queued' THEN ?2 ELSE finished_at END WHERE id = ?1", params![id, Utc::now().timestamp()])
            .map_err(|e| KError::InternalServerError(format!("Cancel job failed: {}", e)))?;
        if changed == 0 {
            return Err(KError::NotFound("Job not found".into()));
        }
        log::info!("job cancel requested job_id={}", id);
        self.notify_workers();
        self.get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))
    }

    pub fn is_cancel_requested(&self, id: &str) -> Result<bool, KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        conn.query_row(
            "SELECT status = 'cancel_requested' FROM jobs WHERE id = ?1",
            params![id],
            |row| row.get(0),
        )
        .map_err(|e| KError::InternalServerError(format!("Read cancellation state failed: {}", e)))
    }

    /// Renew only a still-running claim; never revive a completed/reclaimed Job.
    pub fn heartbeat_claimed(&self, id: &str, lease: &str) -> Result<bool, KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {e}")))?;
        conn.execute(
            "UPDATE jobs SET heartbeat_at=?1 WHERE id=?2 AND status='running' AND worker_id=?3",
            params![Utc::now().timestamp(), id, lease],
        )
        .map(|changed| changed == 1)
        .map_err(|e| KError::InternalServerError(format!("Renew Job lease failed: {e}")))
    }

    pub fn recover_stale(&self, timeout_seconds: i64) -> Result<usize, KError> {
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let now = Utc::now().timestamp();
        let recovered = conn
            .execute("UPDATE jobs SET status = 'queued', worker_id = NULL, scheduled_at = ?1 WHERE status = 'running' AND heartbeat_at IS NOT NULL AND heartbeat_at < ?2", params![now, now - timeout_seconds])
            .map_err(|e| KError::InternalServerError(format!("Recover stale jobs failed: {}", e)))?;
        let cancelled = conn
            .execute("UPDATE jobs SET status = 'cancelled', finished_at = ?1, heartbeat_at = ?1 WHERE status = 'cancel_requested'", params![now])
            .map_err(|e| KError::InternalServerError(format!("Recover cancelled jobs failed: {}", e)))?;
        let changed = recovered + cancelled;
        if changed > 0 {
            self.notify_workers();
        }
        Ok(changed)
    }

    pub(crate) fn next_poll_delay(&self) -> Duration {
        let now = Utc::now().timestamp();
        let next_at = self.db.get().ok().and_then(|conn| {
            conn.query_row(
                "SELECT MIN(next_at) FROM (\
                        SELECT scheduled_at AS next_at FROM jobs \
                        WHERE paused = 0 AND status IN ('queued', 'retrying') \
                        AND scheduled_at IS NOT NULL AND scheduled_at > ?1 \
                        UNION ALL \
                        SELECT ?1 + 1 AS next_at FROM jobs \
                        WHERE paused = 0 AND status IN ('queued', 'retrying') AND scheduled_at IS NULL \
                        UNION ALL \
                        SELECT heartbeat_at + ?2 AS next_at FROM jobs \
                        WHERE status = 'running' AND heartbeat_at IS NOT NULL \
                        AND heartbeat_at + ?2 > ?1 \
                        UNION ALL \
                        SELECT ?1 + 1 AS next_at FROM jobs WHERE status = 'cancel_requested'\
                    )",
                params![now, STALE_TIMEOUT_SECONDS],
                |row| row.get::<_, Option<i64>>(0),
            )
            .ok()
            .flatten()
        });
        let seconds = next_at
            .map(|at| ((at - now).max(1) as u64 / 2).max(MIN_IDLE_POLL_SECONDS))
            .unwrap_or(MAX_IDLE_POLL_SECONDS)
            .max(MIN_IDLE_POLL_SECONDS)
            .min(MAX_IDLE_POLL_SECONDS);
        let event_due = self.db.get().ok().and_then(|conn| conn.query_row(
            "SELECT MIN(scheduled_at) FROM jobs WHERE kind='dispatch_events' AND paused=0 AND status IN ('queued','retrying')",[],|r|r.get::<_,Option<i64>>(0)).ok().flatten());
        let normal = Duration::from_secs(seconds);
        if let Some(at) = event_due {
            let millis = (at * 1000 - chrono::Utc::now().timestamp_millis()).max(100) as u64;
            return normal.min(Duration::from_millis(millis));
        }
        Duration::from_secs(seconds)
    }

    pub fn delete(&self, id: &str) -> Result<(), KError> {
        let record = self
            .get(id)?
            .ok_or_else(|| KError::NotFound("Job not found".into()))?;
        if !Self::is_cancellable_kind(&record.kind) {
            return Err(KError::BadRequest("Job cannot be deleted".into()));
        }
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("Job database error: {}", e)))?;
        let changed = conn
            .execute(
                "DELETE FROM jobs WHERE id = ?1 AND status IN ('succeeded', 'failed', 'cancelled')",
                params![id],
            )
            .map_err(|e| KError::InternalServerError(format!("Delete job failed: {}", e)))?;
        if changed == 0 {
            return Err(KError::BadRequest(
                "Job does not exist or is still active".into(),
            ));
        }
        Ok(())
    }

    fn from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<JobRecord> {
        let kind: String = row.get(1)?;
        let payload: String = row.get(4)?;
        let checkpoint: String = row.get(8)?;
        let result: Option<String> = row.get(9)?;
        Ok(JobRecord {
            id: row.get(0)?,
            category: JobCategory::for_kind(&kind),
            kind: kind.clone(),
            status: row.get(2)?,
            trigger_type: row.get(3)?,
            params: Self::sanitize_params(&payload),
            execution_config: row
                .get::<_, Option<String>>(18)?
                .and_then(|v| serde_json::from_str(&v).ok())
                .unwrap_or_else(|| self_default(&kind)),
            progress: match (row.get(5)?, row.get(6)?, row.get(7)?) {
                (Some(current), Some(total), message) => Some(JobProgress {
                    current,
                    total,
                    message,
                }),
                _ => None,
            },
            checkpoint: serde_json::from_str(&checkpoint)
                .unwrap_or(Value::Object(Default::default())),
            result: result.and_then(|value| serde_json::from_str(&value).ok()),
            error: row.get(10)?,
            retry_count: row.get(11)?,
            created_at: row.get(12)?,
            started_at: row.get(13)?,
            finished_at: row.get(14)?,
            scheduled_at: row.get(15)?,
            heartbeat_at: row.get(16)?,
            paused: row.get(17)?,
        })
    }

    fn sanitize_params(payload: &str) -> Value {
        let mut value = serde_json::from_str(payload).unwrap_or(Value::Object(Default::default()));
        if let Some(object) = value.as_object_mut() {
            object.remove("creator");
        }
        value
    }
}

fn self_default(kind: &str) -> Value {
    let mut v = serde_json::json!({"batch_size":10,"max_batch_seconds":30});
    if kind == "dispatch_events" {
        v["batch_size"] = 32.into();
        v["max_batch_seconds"] = 5.into();
        v["telegram_pacing"] =
            serde_json::to_value(crate::common::env::TelegramPacingConfig::default()).unwrap();
    }
    if kind == "similarity" {
        v["batch_size"] = SIMILARITY_BATCH.into();
        v["max_batch_seconds"] = SIMILARITY_BUDGET_SECONDS.into();
        v["schedule_interval_seconds"] = SIMILARITY_INTERVAL_SECONDS.into();
    } else if kind == "generate_missing_snapshots" {
        v["schedule_interval_seconds"] = 600.into();
    }
    if kind == "crawler" {
        v["max_batch_seconds"] = 60.into();
        v["crawler"] = serde_json::to_value(crate::common::env::CrawlerConfig::default()).unwrap();
    }
    v
}

fn validate_execution(kind: &str, value: &Value) -> Result<(), KError> {
    let obj = value
        .as_object()
        .ok_or_else(|| KError::BadRequest("Invalid execution configuration".into()))?;
    let number = |key: &str, min: u64, max: u64| {
        obj.get(key)
            .and_then(Value::as_u64)
            .is_some_and(|v| (min..=max).contains(&v))
    };
    if !number("batch_size", 1, 100)
        || !number("max_batch_seconds", 1, 600)
        || (matches!(kind, "generate_missing_snapshots" | "similarity")
            && !number("schedule_interval_seconds", 1, 604800))
        || obj.keys().any(|k| {
            !["batch_size", "max_batch_seconds"].contains(&k.as_str())
                && !(kind == "crawler" && k == "crawler")
                && !(kind == "dispatch_events" && k == "telegram_pacing")
                && !(matches!(kind, "generate_missing_snapshots" | "similarity")
                    && k == "schedule_interval_seconds")
        })
    {
        return Err(KError::BadRequest("Invalid execution configuration".into()));
    }
    if kind == "dispatch_events" {
        let pacing = obj
            .get("telegram_pacing")
            .and_then(Value::as_object)
            .filter(|v| {
                [
                    "chat_interval_ms",
                    "bot_interval_ms",
                    "max_chat_interval_ms",
                    "retry_margin_ms",
                    "recovery_successes",
                ]
                .iter()
                .all(|key| v.contains_key(*key))
            })
            .ok_or_else(|| KError::BadRequest("Missing Telegram pacing configuration".into()))?;
        let cfg: crate::common::env::TelegramPacingConfig =
            serde_json::from_value(Value::Object(pacing.clone()))
                .map_err(|_| KError::BadRequest("Invalid Telegram pacing configuration".into()))?;
        cfg.validate().map_err(|e| KError::BadRequest(e.into()))?;
    }
    if kind == "crawler" {
        let cfg: crate::common::env::CrawlerConfig = serde_json::from_value(
            obj.get("crawler")
                .cloned()
                .ok_or_else(|| KError::BadRequest("Missing crawler configuration".into()))?,
        )
        .map_err(|_| KError::BadRequest("Invalid crawler configuration".into()))?;
        cfg.validate().map_err(KError::BadRequest)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db;
    use crate::worker::{JobContext, JobHandler, JobStep, JobWorker};
    use serde_json::json;
    use std::fs;
    use std::path::PathBuf;
    use std::thread;
    use std::time::Instant;

    struct TestDatabase {
        service: JobService,
        path: PathBuf,
    }

    impl TestDatabase {
        fn new() -> Self {
            let path =
                std::env::temp_dir().join(format!("picfolio-job-test-{}.db", Uuid::new_v4()));
            db::init_db(path.to_str().expect("test database path must be UTF-8"))
                .expect("test database must initialize");
            let pool = db::DbPool::builder()
                .max_size(4)
                .build(db::SqliteManager::new(&path))
                .expect("test database pool must initialize");
            pool.get().unwrap().execute("DELETE FROM jobs", []).unwrap();
            Self {
                service: JobService::new(pool),
                path,
            }
        }
    }

    impl Drop for TestDatabase {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.path);
            let _ = fs::remove_file(self.path.with_extension("db-shm"));
            let _ = fs::remove_file(self.path.with_extension("db-wal"));
        }
    }

    struct CancellingHandler {
        service: JobService,
    }

    impl JobHandler for CancellingHandler {
        fn kind(&self) -> &'static str {
            "cancel_test"
        }

        fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
            self.service.request_cancel(&context.job_id)?;
            Ok(JobStep::Continue)
        }
    }

    #[test]
    fn paused_periodic_jobs_keep_progress_and_are_not_claimed_until_resumed() {
        let database = TestDatabase::new();
        let service = &database.service;
        let id = service
            .create("crawler", "periodic", json!({}), None)
            .unwrap();
        service
            .update_checkpoint(&id, &json!({"cursor": 42}), 7, 10, None)
            .unwrap();
        let paused = service.set_paused(&id, true).unwrap();
        assert!(paused.paused);
        assert_eq!(paused.status, "queued");
        assert!(service.claim_next("worker").unwrap().is_none());
        assert_eq!(
            service.next_poll_delay(),
            Duration::from_secs(MAX_IDLE_POLL_SECONDS)
        );
        assert!(matches!(service.run_now(&id), Err(KError::Conflict(_))));
        let restarted = JobService::new(service.db.clone());
        assert!(restarted.get(&id).unwrap().unwrap().paused);
        assert!(restarted.claim_next("after-restart").unwrap().is_none());
        service
            .db
            .get()
            .unwrap()
            .execute(
                "UPDATE jobs SET scheduled_at = ?1 WHERE id = ?2",
                params![Utc::now().timestamp() + 3600, id],
            )
            .unwrap();
        let wake_token = service.wake_token();
        let resumed = service.set_paused(&id, false).unwrap();
        assert_ne!(service.wake_token(), wake_token);
        assert!(resumed.scheduled_at.unwrap() <= Utc::now().timestamp());
        assert!(!resumed.paused);
        assert_eq!(resumed.checkpoint, json!({"cursor": 42}));
        assert_eq!(service.claim_next("worker").unwrap().unwrap().0, id);
        service.set_paused(&id, true).unwrap();
        // Pausing never invalidates the in-flight worker's lease or its progress write.
        assert!(
            service
                .update_checkpoint_claimed(&id, Some("worker"), &json!({"cursor": 43}), 8, 10, None)
                .unwrap()
        );
        assert!(
            service
                .requeue_claimed(&id, Some("worker"), Some(0))
                .unwrap()
        );
        assert!(service.claim_next("other").unwrap().is_none());
        assert_eq!(
            service.get(&id).unwrap().unwrap().checkpoint,
            json!({"cursor": 43})
        );
        service.set_paused(&id, false).unwrap();
        assert_eq!(service.claim_next("resumed").unwrap().unwrap().0, id);
        service.set_paused(&id, true).unwrap();
        service
            .db
            .get()
            .unwrap()
            .execute("UPDATE jobs SET heartbeat_at = 0 WHERE id = ?1", [&id])
            .unwrap();
        service.recover_stale(60).unwrap();
        assert!(service.get(&id).unwrap().unwrap().paused);
        assert!(service.claim_next("recovered").unwrap().is_none());
    }

    #[test]
    fn pause_controls_reject_one_off_and_preserve_failed_state() {
        let database = TestDatabase::new();
        let service = &database.service;
        let one_off = service
            .create("eagle_import", "manual", json!({}), None)
            .unwrap();
        assert!(matches!(
            service.set_paused(&one_off, true),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.set_paused("missing", false),
            Err(KError::NotFound(_))
        ));
        let id = service
            .create("crawler", "periodic", json!({}), None)
            .unwrap();
        service.db.get().unwrap().execute("UPDATE jobs SET status = 'failed', error = 'failure', retry_count = 3 WHERE id = ?1", [&id]).unwrap();
        service.set_paused(&id, true).unwrap();
        assert!(matches!(
            service.retry_failed(&id),
            Err(KError::Conflict(_))
        ));
        let resumed = service.set_paused(&id, false).unwrap();
        assert_eq!(resumed.status, "failed");
        assert_eq!(resumed.error.as_deref(), Some("failure"));
        assert_eq!(resumed.retry_count, 3);
        assert!(!service.retry_failed(&id).unwrap().paused);
        service
            .db
            .get()
            .unwrap()
            .execute("UPDATE jobs SET status = 'cancelled' WHERE id = ?1", [&id])
            .unwrap();
        assert!(matches!(
            service.set_paused(&id, true),
            Err(KError::Conflict(_))
        ));
    }

    #[test]
    fn dispatch_pacing_requires_complete_valid_job_configuration() {
        let mut cfg = self_default("dispatch_events");
        assert!(validate_execution("dispatch_events", &cfg).is_ok());
        cfg["telegram_pacing"]["chat_interval_ms"] = 7000.into();
        assert!(validate_execution("dispatch_events", &cfg).is_ok());
        cfg["telegram_pacing"]["max_chat_interval_ms"] = 1000.into();
        assert!(validate_execution("dispatch_events", &cfg).is_err());
        cfg["telegram_pacing"] = serde_json::json!({});
        assert!(validate_execution("dispatch_events", &cfg).is_err());
    }

    #[test]
    fn execution_time_budget_accepts_up_to_ten_minutes() {
        let mut config = self_default("crawler");
        assert_eq!(config["max_batch_seconds"], 60);
        config["max_batch_seconds"] = 600.into();
        assert!(validate_execution("crawler", &config).is_ok());
        config["max_batch_seconds"] = 601.into();
        assert!(validate_execution("crawler", &config).is_err());
        config["max_batch_seconds"] = 0.into();
        assert!(validate_execution("crawler", &config).is_err());
    }

    #[test]
    fn similarity_defaults_limit_load_and_preserve_saved_settings() {
        let db = crate::test_support::TestDatabase::new();
        let service = JobService::new(db.pool.clone());
        let mut config = db.config();
        let jobs = &mut std::sync::Arc::make_mut(&mut config).jobs;
        jobs.batch_size = 32;
        jobs.max_batch_seconds = 30;
        db.pool.get().unwrap().execute("INSERT INTO jobs(id,kind,status,trigger_type,created_at) VALUES('sim','similarity','queued','periodic',0)",[]).unwrap();
        service.initialize_execution_configs(&config).unwrap();
        let defaults =
            json!({"batch_size":8,"max_batch_seconds":5,"schedule_interval_seconds":300});
        assert_eq!(self_default("similarity"), defaults);
        assert_eq!(
            service.get("sim").unwrap().unwrap().execution_config,
            defaults
        );
        let custom = json!({"batch_size":2,"max_batch_seconds":2,"schedule_interval_seconds":900});
        service.set_execution_config("sim", custom.clone()).unwrap();
        service.initialize_execution_configs(&config).unwrap();
        assert_eq!(
            service.get("sim").unwrap().unwrap().execution_config,
            custom
        );
    }

    #[test]
    fn execution_configuration_is_independent_and_validated() {
        let db = TestDatabase::new();
        let service = &db.service;
        let a = service
            .create("eagle_import", "manual", json!({}), None)
            .unwrap();
        let b = service
            .create("eagle_import", "manual", json!({}), None)
            .unwrap();
        let changed = json!({"batch_size": 3, "max_batch_seconds": 12});
        service.set_execution_config(&a, changed.clone()).unwrap();
        assert_eq!(service.get(&a).unwrap().unwrap().execution_config, changed);
        assert_eq!(
            service.get(&b).unwrap().unwrap().execution_config["batch_size"],
            10
        );
        assert!(
            service
                .set_execution_config(&a, json!({"batch_size": 0, "max_batch_seconds": 12}))
                .is_err()
        );
        assert_eq!(service.get(&a).unwrap().unwrap().execution_config, changed);
    }

    #[test]
    fn worker_uses_the_config_of_the_claimed_job() {
        struct Inspect;
        impl JobHandler for Inspect {
            fn kind(&self) -> &'static str {
                "inspect-config"
            }
            fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
                Ok(JobStep::Complete(json!({"batch_size": context.batch_size})))
            }
        }
        let db = TestDatabase::new();
        let service = db.service.clone();
        let a = service
            .create("inspect-config", "manual", json!({}), None)
            .unwrap();
        let b = service
            .create("inspect-config", "manual", json!({}), None)
            .unwrap();
        service
            .set_execution_config(&a, json!({"batch_size": 3, "max_batch_seconds": 30}))
            .unwrap();
        service
            .set_execution_config(&b, json!({"batch_size": 7, "max_batch_seconds": 30}))
            .unwrap();
        let mut worker = JobWorker::new(service.clone());
        worker.register(Arc::new(Inspect));
        for _ in 0..2 {
            let (id, kind, payload, checkpoint) =
                service.claim_next("test-worker").unwrap().unwrap();
            worker.execute_claimed(id, kind, payload, checkpoint);
        }
        assert_eq!(
            service.get(&a).unwrap().unwrap().result.unwrap()["batch_size"],
            3
        );
        assert_eq!(
            service.get(&b).unwrap().unwrap().result.unwrap()["batch_size"],
            7
        );
    }

    #[test]
    fn periodic_initialization_keeps_pause_settings() {
        let database = TestDatabase::new();
        let service = &database.service;
        service.ensure_periodic_snapshot_jobs().unwrap();
        service.set_paused("periodic-snapshot-0", true).unwrap();
        service.ensure_periodic_snapshot_jobs().unwrap();
        assert!(service.get("periodic-snapshot-0").unwrap().unwrap().paused);
        assert!(service.claim_next("worker").unwrap().is_none());
    }

    #[test]
    fn retrying_job_is_claimed_when_schedule_is_due() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create(
                "generate_snapshot",
                "manual",
                json!({"item_ids": [1]}),
                Some(1),
            )
            .expect("job must be created");
        database
            .service
            .claim_next("worker-1")
            .expect("job claim must succeed")
            .expect("job must be claimable");
        database
            .service
            .retry(&id, "temporary failure".into())
            .expect("job retry must succeed");
        assert_eq!(
            database.service.get(&id).unwrap().unwrap().status,
            "retrying"
        );

        let conn = database.service.db.get().unwrap();
        conn.execute(
            "UPDATE jobs SET scheduled_at = 0 WHERE id = ?1",
            params![id],
        )
        .unwrap();
        drop(conn);

        let claimed = database
            .service
            .claim_next("worker-2")
            .expect("retry claim must succeed")
            .expect("due retry must be claimable");
        assert_eq!(claimed.0, id);
        let job = database.service.get(&id).unwrap().unwrap();
        assert_eq!(job.status, "running");
        assert_eq!(job.retry_count, 1);
    }

    #[test]
    fn creating_a_job_wakes_an_idle_worker_without_waiting_for_the_poll_timeout() {
        let database = TestDatabase::new();
        let waiting_service = database.service.clone();
        let token = waiting_service.wake_token();
        let started_at = Instant::now();
        let waiter = thread::spawn(move || {
            waiting_service.wait_for_work_since(token, Duration::from_secs(5));
        });

        database
            .service
            .create("eagle_import", "manual", json!({}), Some(1))
            .unwrap();
        waiter.join().unwrap();
        assert!(started_at.elapsed() < Duration::from_secs(1));
    }

    #[test]
    fn cancel_requested_job_is_finalized_during_recovery() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create(
                "generate_snapshot",
                "manual",
                json!({"item_ids": [1]}),
                Some(1),
            )
            .unwrap();
        database
            .service
            .claim_next("worker-1")
            .unwrap()
            .expect("job must be claimable");
        let job = database.service.request_cancel(&id).unwrap();
        assert_eq!(job.status, "cancel_requested");

        assert_eq!(database.service.recover_stale(60).unwrap(), 1);
        let job = database.service.get(&id).unwrap().unwrap();
        assert_eq!(job.status, "cancelled");
        assert!(job.finished_at.is_some());
    }

    #[test]
    fn worker_finalizes_cancellation_requested_during_a_batch() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("cancel_test", "manual", json!({}), Some(1))
            .unwrap();
        let claimed = database
            .service
            .claim_next("worker-1")
            .unwrap()
            .expect("job must be claimable");
        let mut worker = JobWorker::new(database.service.clone());
        worker.register(Arc::new(CancellingHandler {
            service: database.service.clone(),
        }));

        worker.execute_claimed(claimed.0, claimed.1, claimed.2, claimed.3);

        let job = database.service.get(&id).unwrap().unwrap();
        assert_eq!(job.status, "cancelled");
        assert!(job.finished_at.is_some());
    }

    #[test]
    fn completed_job_exposes_result_and_sanitized_params() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create(
                "eagle_import",
                "manual",
                json!({"root_dir": "/library", "creator": 42}),
                Some(42),
            )
            .unwrap();
        database
            .service
            .claim_next("worker-1")
            .unwrap()
            .expect("job must be claimable");
        database
            .service
            .complete(&id, json!({"items_imported": 3}))
            .unwrap();

        let job = database.service.get(&id).unwrap().unwrap();
        assert_eq!(job.status, "succeeded");
        assert_eq!(job.params, json!({"root_dir": "/library"}));
        assert_eq!(job.result, Some(json!({"items_imported": 3})));
    }

    #[test]
    fn stale_running_job_returns_to_queue() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create(
                "generate_snapshot",
                "scheduler",
                json!({"item_ids": [1]}),
                None,
            )
            .unwrap();
        database
            .service
            .claim_next("worker-1")
            .unwrap()
            .expect("job must be claimable");
        let conn = database.service.db.get().unwrap();
        conn.execute(
            "UPDATE jobs SET heartbeat_at = 0 WHERE id = ?1",
            params![id],
        )
        .unwrap();
        drop(conn);

        assert_eq!(database.service.recover_stale(60).unwrap(), 1);
        assert_eq!(database.service.get(&id).unwrap().unwrap().status, "queued");
    }

    #[test]
    fn stale_worker_cannot_overwrite_a_reclaimed_job() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("lease-test", "manual", json!({}), None)
            .unwrap();
        database.service.claim_next("worker-a").unwrap().unwrap();
        let conn = database.service.db.get().unwrap();
        conn.execute(
            "UPDATE jobs SET heartbeat_at = 0 WHERE id = ?1",
            params![id],
        )
        .unwrap();
        drop(conn);

        database.service.recover_stale(60).unwrap();
        database.service.claim_next("worker-b").unwrap().unwrap();

        assert!(
            !database
                .service
                .update_checkpoint_claimed(&id, Some("worker-a"), &json!({"cursor": 1}), 1, 2, None)
                .unwrap()
        );
        assert!(
            !database
                .service
                .requeue_claimed(&id, Some("worker-a"), None)
                .unwrap()
        );
        let job = database.service.get(&id).unwrap().unwrap();
        assert_eq!(job.status, "running");
        assert_eq!(job.checkpoint, json!({}));
    }

    #[test]
    fn idle_polling_waits_halfway_to_the_next_scheduled_job() {
        let database = TestDatabase::new();
        assert_eq!(
            database.service.next_poll_delay(),
            Duration::from_secs(3600)
        );

        let id = database
            .service
            .create("delayed", "manual", json!({}), None)
            .unwrap();
        let conn = database.service.db.get().unwrap();
        conn.execute(
            "UPDATE jobs SET scheduled_at = ?1 WHERE id = ?2",
            params![Utc::now().timestamp() + 3600, id],
        )
        .unwrap();
        drop(conn);

        let delay = database.service.next_poll_delay().as_secs();
        assert!((1799..=1800).contains(&delay));
    }

    #[test]
    fn claim_prefers_ready_high_priority_jobs_and_skips_future_schedules() {
        let database = TestDatabase::new();
        let low = database
            .service
            .create("low", "manual", json!({}), None)
            .unwrap();
        let high = database
            .service
            .create("high", "manual", json!({}), None)
            .unwrap();
        let deferred = database
            .service
            .create("deferred", "manual", json!({}), None)
            .unwrap();
        let conn = database.service.db.get().unwrap();
        conn.execute("UPDATE jobs SET priority = 10 WHERE id = ?1", params![high])
            .unwrap();
        conn.execute(
            "UPDATE jobs SET priority = 20, scheduled_at = ?2 WHERE id = ?1",
            params![deferred, Utc::now().timestamp() + 3600],
        )
        .unwrap();
        drop(conn);

        let first = database.service.claim_next("worker-1").unwrap().unwrap();
        assert_eq!(first.0, high);
        let second = database.service.claim_next("worker-2").unwrap().unwrap();
        assert_eq!(second.0, low);
        assert!(database.service.claim_next("worker-3").unwrap().is_none());
        assert_eq!(
            database.service.get(&deferred).unwrap().unwrap().status,
            "queued"
        );
    }

    #[test]
    fn list_page_clamps_bounds_and_filters_status_and_kind() {
        let database = TestDatabase::new();
        let queued_a = database
            .service
            .create("kind-a", "manual", json!({"index": 1}), None)
            .unwrap();
        database
            .service
            .create("kind-a", "manual", json!({"index": 2}), None)
            .unwrap();
        let cancelled_b = database
            .service
            .create("kind-b", "manual", json!({}), None)
            .unwrap();
        database.service.request_cancel(&cancelled_b).unwrap();

        let clamped = database.service.list_page(None, None, None, 0, 0).unwrap();
        assert_eq!((clamped.page, clamped.page_size, clamped.total), (1, 1, 3));
        assert_eq!(clamped.items.len(), 1);

        let queued = database
            .service
            .list_page(Some("queued"), Some("kind-a"), None, 1, 1000)
            .unwrap();
        assert_eq!(queued.page_size, 100);
        assert_eq!(queued.total, 2);
        assert_eq!(queued.items.len(), 2);
        assert!(queued.items.iter().all(|job| job.kind == "kind-a"));
        assert!(queued.items.iter().all(|job| job.status == "queued"));
        assert!(queued.items.iter().any(|job| job.id == queued_a));

        let empty = database
            .service
            .list_page(Some("failed"), Some("kind-a"), None, 1, 20)
            .unwrap();
        assert_eq!(empty.total, 0);
        assert!(empty.items.is_empty());
    }

    #[test]
    fn category_filter_keeps_background_jobs_visible_beyond_manual_history() {
        let database = TestDatabase::new();
        let mut background_ids = Vec::new();
        for kind in BACKGROUND_JOB_KINDS {
            // Category belongs to the handler kind, not to the last trigger.
            background_ids.push(
                database
                    .service
                    .create(kind, "manual", json!({}), None)
                    .unwrap(),
            );
        }
        for _ in 0..60 {
            database
                .service
                .create("refresh_thumbnails", "manual", json!({}), None)
                .unwrap();
        }
        let page = database
            .service
            .list_page(None, None, Some(JobCategory::Background), 1, 50)
            .unwrap();
        assert_eq!(page.total, BACKGROUND_JOB_KINDS.len() as u64);
        assert_eq!(page.items.len(), BACKGROUND_JOB_KINDS.len());
        for job in page.items {
            assert_eq!(job.category, JobCategory::Background);
            assert!(background_ids.contains(&job.id));
            assert_eq!(
                database.service.run_now(&job.id).unwrap().category,
                JobCategory::Background
            );
            assert!(matches!(
                database.service.request_cancel(&job.id),
                Err(KError::BadRequest(_))
            ));
            database
                .service
                .db
                .get()
                .unwrap()
                .execute(
                    "UPDATE jobs SET status = 'running' WHERE id = ?1",
                    [&job.id],
                )
                .unwrap();
            database
                .service
                .fail(&job.id, "test failure".into())
                .unwrap();
            assert!(matches!(
                database.service.delete(&job.id),
                Err(KError::BadRequest(_))
            ));
            assert_eq!(
                database.service.retry_failed(&job.id).unwrap().category,
                JobCategory::Background
            );
        }
        let first = database
            .service
            .list_page(Some("queued"), None, Some(JobCategory::OneOff), 1, 50)
            .unwrap();
        let second = database
            .service
            .list_page(
                None,
                Some("refresh_thumbnails"),
                Some(JobCategory::OneOff),
                2,
                50,
            )
            .unwrap();
        assert_eq!(first.total, 60);
        assert_eq!(first.items.len(), 50);
        assert_eq!(second.total, 60);
        assert_eq!(second.items.len(), 10);
        assert!(
            first
                .items
                .iter()
                .chain(&second.items)
                .all(|job| job.category == JobCategory::OneOff)
        );
        assert!(
            first
                .items
                .iter()
                .all(|job| !second.items.iter().any(|other| other.id == job.id))
        );
        let empty = database
            .service
            .list_page(None, Some("crawler"), Some(JobCategory::OneOff), 1, 20)
            .unwrap();
        assert_eq!(empty.total, 0);
        assert!(empty.items.is_empty());
    }

    #[test]
    fn retries_exhaust_the_policy_then_terminal_jobs_can_be_deleted() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("generate_snapshot", "manual", json!({}), None)
            .unwrap();
        assert!(matches!(
            database.service.delete(&id),
            Err(KError::BadRequest(_))
        ));

        for retry_count in 1..=3 {
            database
                .service
                .claim_next("retry-worker")
                .unwrap()
                .unwrap();
            database
                .service
                .retry(&id, format!("failure-{retry_count}"))
                .unwrap();
            let record = database.service.get(&id).unwrap().unwrap();
            assert_eq!(record.status, "retrying");
            assert_eq!(record.retry_count, retry_count);
            let conn = database.service.db.get().unwrap();
            conn.execute(
                "UPDATE jobs SET scheduled_at = 0 WHERE id = ?1",
                params![id],
            )
            .unwrap();
        }

        database
            .service
            .claim_next("final-worker")
            .unwrap()
            .unwrap();
        database.service.retry(&id, "final failure".into()).unwrap();
        let failed = database.service.get(&id).unwrap().unwrap();
        assert_eq!(failed.status, "failed");
        assert_eq!(failed.retry_count, 3);
        assert_eq!(failed.error.as_deref(), Some("final failure"));
        assert!(failed.finished_at.is_some());

        database.service.delete(&id).unwrap();
        assert!(database.service.get(&id).unwrap().is_none());
    }

    #[test]
    fn retry_failed_job_requeues_from_its_checkpoint() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("retryable", "manual", json!({}), None)
            .unwrap();
        database
            .service
            .update_checkpoint(&id, &json!({"cursor": 42}), 42, 100, Some("batch complete"))
            .unwrap();
        database.service.claim_next("worker-1").unwrap().unwrap();
        database
            .service
            .fail(&id, "temporary failure".into())
            .unwrap();

        let retried = database.service.retry_failed(&id).unwrap();
        assert_eq!(retried.status, "queued");
        assert_eq!(retried.checkpoint, json!({"cursor": 42}));
        assert_eq!(retried.retry_count, 0);
        assert_eq!(retried.error, None);
        assert_eq!(retried.finished_at, None);
        assert_eq!(retried.progress.unwrap().current, 42);
    }

    #[test]
    fn run_now_makes_a_delayed_job_claimable_without_changing_checkpoint() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("delayed", "manual", json!({}), None)
            .unwrap();
        database
            .service
            .update_checkpoint(&id, &json!({"cursor": 7}), 7, 9, None)
            .unwrap();
        database.service.claim_next("worker-1").unwrap().unwrap();
        database
            .service
            .requeue(&id, Some(Utc::now().timestamp() + 3600))
            .unwrap();

        let run_now = database.service.run_now(&id).unwrap();
        assert_eq!(run_now.status, "queued");
        assert_eq!(run_now.checkpoint, json!({"cursor": 7}));
        assert!(run_now.scheduled_at.unwrap() <= Utc::now().timestamp());
        assert!(run_now.heartbeat_at.is_none());

        database.service.claim_next("worker-2").unwrap().unwrap();
        assert!(matches!(
            database.service.run_now(&id),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn checkpoints_only_update_active_jobs_and_preserve_progress_messages() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("checkpoint", "manual", json!({}), None)
            .unwrap();
        database
            .service
            .update_checkpoint(&id, &json!({"cursor": 5}), 5, 12, Some("batch complete"))
            .unwrap();
        let record = database.service.get(&id).unwrap().unwrap();
        assert_eq!(record.checkpoint, json!({"cursor": 5}));
        let progress = record.progress.unwrap();
        assert_eq!((progress.current, progress.total), (5, 12));
        assert_eq!(progress.message.as_deref(), Some("batch complete"));

        database.service.request_cancel(&id).unwrap();
        assert!(matches!(
            database
                .service
                .update_checkpoint(&id, &json!({}), 6, 12, None),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            database
                .service
                .update_checkpoint("missing", &json!({}), 0, 0, None),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn malformed_stored_json_falls_back_to_safe_empty_values() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("malformed", "manual", json!({}), None)
            .unwrap();
        let conn = database.service.db.get().unwrap();
        conn.execute(
            "UPDATE jobs SET payload = 'not-json', checkpoint = 'not-json', result = 'not-json' WHERE id = ?1",
            params![id],
        )
        .unwrap();
        drop(conn);

        let record = database.service.get(&id).unwrap().unwrap();
        assert_eq!(record.params, json!({}));
        assert_eq!(record.checkpoint, json!({}));
        assert_eq!(record.result, None);
    }

    #[test]
    fn active_kind_only_counts_non_terminal_jobs() {
        let database = TestDatabase::new();
        assert!(!database.service.has_active_kind("snapshot").unwrap());
        let id = database
            .service
            .create("snapshot", "manual", json!({}), None)
            .unwrap();
        assert!(database.service.has_active_kind("snapshot").unwrap());

        database.service.request_cancel(&id).unwrap();
        assert!(!database.service.has_active_kind("snapshot").unwrap());
    }

    #[test]
    fn requeue_respects_the_new_schedule_and_preserves_the_first_start_time() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("requeue", "manual", json!({}), None)
            .unwrap();
        database.service.claim_next("worker-1").unwrap().unwrap();
        let first_started_at = database
            .service
            .get(&id)
            .unwrap()
            .unwrap()
            .started_at
            .unwrap();
        database
            .service
            .requeue(&id, Some(Utc::now().timestamp() + 3600))
            .unwrap();
        assert!(database.service.claim_next("worker-2").unwrap().is_none());

        let conn = database.service.db.get().unwrap();
        conn.execute(
            "UPDATE jobs SET scheduled_at = 0 WHERE id = ?1",
            params![id],
        )
        .unwrap();
        drop(conn);
        database.service.claim_next("worker-2").unwrap().unwrap();
        let record = database.service.get(&id).unwrap().unwrap();
        assert_eq!(record.status, "running");
        assert_eq!(record.started_at, Some(first_started_at));
    }

    #[test]
    fn worker_marks_jobs_failed_when_no_handler_is_registered() {
        let database = TestDatabase::new();
        let id = database
            .service
            .create("unknown-handler", "manual", json!({}), None)
            .unwrap();
        let claimed = database.service.claim_next("worker").unwrap().unwrap();
        JobWorker::new(database.service.clone())
            .execute_claimed(claimed.0, claimed.1, claimed.2, claimed.3);

        let record = database.service.get(&id).unwrap().unwrap();
        assert_eq!(record.status, "failed");
        assert_eq!(record.error.as_deref(), Some("No handler registered"));
        assert!(record.finished_at.is_some());
    }
}
