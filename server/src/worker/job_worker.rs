use crate::common::response::KError;
use crate::service::job_service::JobService;
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use uuid::Uuid;

const STALE_TIMEOUT_SECONDS: i64 = 60;

/// Lifetime-bound renewal while a synchronous handler waits or performs I/O.
/// Stopping execution drops the guard and promptly joins its renewal thread.
struct LeaseHeartbeat {
    stop: Arc<(Mutex<bool>, Condvar)>,
    thread: Option<thread::JoinHandle<()>>,
}
impl LeaseHeartbeat {
    fn start(
        service: JobService,
        id: String,
        lease: String,
        interval: Duration,
    ) -> std::io::Result<Self> {
        let stop = Arc::new((Mutex::new(false), Condvar::new()));
        let signal = stop.clone();
        let thread = thread::Builder::new()
            .name("job-lease-heartbeat".into())
            .spawn(move || {
                loop {
                    let (lock, wake) = &*signal;
                    let stopped = lock.lock().unwrap_or_else(|e| e.into_inner());
                    let (stopped, _) = wake
                        .wait_timeout_while(stopped, interval, |stop| !*stop)
                        .unwrap_or_else(|e| e.into_inner());
                    if *stopped {
                        break;
                    }
                    drop(stopped);
                    match service.heartbeat_claimed(&id, &lease) {
                        Ok(true) => {}
                        Ok(false) => break,
                        Err(error) => {
                            log::warn!("job heartbeat failed job_id={} error={}", id, error)
                        }
                    }
                }
            })?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}
impl Drop for LeaseHeartbeat {
    fn drop(&mut self) {
        let (lock, wake) = &*self.stop;
        *lock.lock().unwrap_or_else(|e| e.into_inner()) = true;
        wake.notify_all();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

fn default_interval(kind: &str) -> u64 {
    match kind {
        "crawler" => 1800,
        _ => 0,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum JobStep {
    Continue,
    Reschedule(i64),
    Complete(Value),
    Cancel,
}

pub struct JobContext {
    pub job_id: String,
    pub lease_id: Option<String>,
    pub payload: Value,
    pub checkpoint: Value,
    pub execution_config: Value,
    pub batch_size: usize,
    pub schedule_interval_seconds: u64,
    deadline: Instant,
}

impl JobContext {
    #[cfg(test)]
    pub fn new(job_id: String, payload: Value, checkpoint: Value, batch_size: usize) -> Self {
        Self::with_deadline(
            job_id,
            None,
            payload,
            checkpoint,
            batch_size,
            600,
            Duration::from_secs(30),
        )
    }

    fn with_deadline(
        job_id: String,
        lease_id: Option<String>,
        payload: Value,
        checkpoint: Value,
        batch_size: usize,
        schedule_interval_seconds: u64,
        max_duration: Duration,
    ) -> Self {
        Self {
            job_id,
            lease_id,
            payload,
            checkpoint,
            execution_config: Value::Null,
            batch_size: batch_size.clamp(1, 100),
            schedule_interval_seconds,
            deadline: Instant::now() + max_duration,
        }
    }

    pub fn should_yield(&self) -> bool {
        Instant::now() >= self.deadline
    }
}

pub trait JobHandler: Send + Sync {
    fn kind(&self) -> &'static str;
    fn execute(&self, context: JobContext) -> Result<JobStep, KError>;
}

pub struct JobWorker {
    service: JobService,
    handlers: HashMap<&'static str, Arc<dyn JobHandler>>,
    batch_size: usize,
    max_batch_duration: Duration,
    kind_configs: HashMap<String, (usize, Duration, u64)>,
}

impl JobWorker {
    pub fn new(service: JobService) -> Self {
        Self {
            service,
            handlers: HashMap::new(),
            batch_size: 10,
            max_batch_duration: Duration::from_secs(30),
            kind_configs: HashMap::new(),
        }
    }

    pub fn register(&mut self, handler: Arc<dyn JobHandler>) {
        self.handlers.insert(handler.kind(), handler);
    }

    pub fn configure_batch_execution(&mut self, batch_size: usize, max_batch_seconds: u64) {
        self.batch_size = batch_size.clamp(1, 100);
        self.max_batch_duration = Duration::from_secs(max_batch_seconds.clamp(1, 600));
    }

    pub fn configure_batch_execution_with_kinds(
        &mut self,
        batch_size: usize,
        max_batch_seconds: u64,
        kind_configs: HashMap<String, (Option<usize>, Option<u64>, Option<u64>)>,
    ) {
        self.configure_batch_execution(batch_size, max_batch_seconds);
        self.kind_configs = kind_configs
            .into_iter()
            .map(|(kind, (kind_batch_size, kind_seconds, kind_interval))| {
                let interval = kind_interval.unwrap_or_else(|| default_interval(&kind));
                let default_batch = if kind == "dispatch_events" {
                    32
                } else {
                    batch_size
                };
                let default_seconds = if kind == "dispatch_events" {
                    5
                } else {
                    max_batch_seconds
                };
                (
                    kind,
                    (
                        kind_batch_size.unwrap_or(default_batch).clamp(1, 100),
                        Duration::from_secs(kind_seconds.unwrap_or(default_seconds).clamp(1, 600)),
                        interval,
                    ),
                )
            })
            .collect();
    }

    pub fn start_with_concurrency(self, concurrency: usize) {
        let service = self.service;
        let handlers = Arc::new(self.handlers);
        let batch_size = self.batch_size;
        let max_batch_duration = self.max_batch_duration;
        let kind_configs = Arc::new(self.kind_configs);
        for index in 0..concurrency.clamp(1, 32) {
            let service = service.clone();
            let handlers = handlers.clone();
            let kind_configs = kind_configs.clone();
            let worker_id = format!("{}-{}", Uuid::new_v4(), index);
            thread::Builder::new()
                .name(format!("job-worker-{}", index))
                .spawn(move || {
                    Self::run(
                        service,
                        handlers,
                        kind_configs,
                        worker_id,
                        batch_size,
                        max_batch_duration,
                    )
                })
                .expect("failed to spawn job worker");
        }
    }

    fn run(
        service: JobService,
        handlers: Arc<HashMap<&'static str, Arc<dyn JobHandler>>>,
        kind_configs: Arc<HashMap<String, (usize, Duration, u64)>>,
        worker_id: String,
        batch_size: usize,
        max_batch_duration: Duration,
    ) {
        loop {
            let wake_token = service.wake_token();
            let _ = service.recover_stale(STALE_TIMEOUT_SECONDS);
            let lease_id = format!("{}:{}", worker_id, Uuid::new_v4());
            match service.claim_next(&lease_id) {
                Ok(Some((id, kind, payload, checkpoint))) => {
                    log::info!(
                        "job claimed job_id={} kind={} worker_id={} lease_id={}",
                        id,
                        kind,
                        worker_id,
                        lease_id
                    );
                    let kind_settings = kind_configs.get(&kind).copied();
                    let interval = kind_settings
                        .map(|settings| settings.2)
                        .unwrap_or_else(|| default_interval(&kind));
                    Self::execute_claimed_inner(
                        &service,
                        &handlers,
                        id,
                        kind.clone(),
                        payload,
                        checkpoint,
                        kind_settings.map(|settings| settings.0).unwrap_or(
                            if kind == "dispatch_events" {
                                32
                            } else {
                                batch_size
                            },
                        ),
                        kind_settings.map(|settings| settings.1).unwrap_or(
                            if kind == "dispatch_events" {
                                Duration::from_secs(5)
                            } else {
                                max_batch_duration
                            },
                        ),
                        interval,
                        Some(lease_id.as_str()),
                    );
                }
                Ok(None) => service.wait_for_work_since(wake_token, service.next_poll_delay()),
                Err(error) => {
                    log::error!("job worker error: {:?}", error);
                    thread::sleep(Duration::from_secs(2));
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn execute_claimed(
        &self,
        id: String,
        kind: String,
        payload: Value,
        checkpoint: Value,
    ) {
        Self::execute_claimed_inner(
            &self.service,
            &self.handlers,
            id,
            kind,
            payload,
            checkpoint,
            self.batch_size,
            self.max_batch_duration,
            600,
            None,
        );
    }

    fn execute_claimed_inner(
        service: &JobService,
        handlers: &HashMap<&'static str, Arc<dyn JobHandler>>,
        id: String,
        kind: String,
        payload: Value,
        checkpoint: Value,
        batch_size: usize,
        max_batch_duration: Duration,
        schedule_interval_seconds: u64,
        lease_id: Option<&str>,
    ) {
        let started_at = Instant::now();
        let Some(handler) = handlers.get(kind.as_str()) else {
            log::error!("job failed job_id={} kind={} reason=no_handler", id, kind);
            let _ = service.fail_claimed(&id, lease_id, "No handler registered".into());
            return;
        };
        if service.is_cancel_requested(&id).unwrap_or(false) {
            log::info!("job cancelled before execution job_id={} kind={}", id, kind);
            let _ = service.cancelled_claimed(&id, lease_id);
            return;
        }
        let _heartbeat = if let Some(lease) = lease_id {
            match LeaseHeartbeat::start(
                service.clone(),
                id.clone(),
                lease.into(),
                Duration::from_secs(15),
            ) {
                Ok(guard) => Some(guard),
                Err(error) => {
                    log::error!(
                        "job heartbeat could not start job_id={} error={}",
                        id,
                        error
                    );
                    let _ =
                        service.fail_claimed(&id, lease_id, "Unable to start Job heartbeat".into());
                    return;
                }
            }
        } else {
            None
        };
        let execution = match service.get(&id) {
            Ok(Some(job)) => job.execution_config,
            _ => {
                let _ = service.fail_claimed(&id, lease_id, "Cannot read job configuration".into());
                return;
            }
        };
        let batch_size = execution
            .get("batch_size")
            .and_then(Value::as_u64)
            .map(|v| v as usize)
            .unwrap_or(batch_size);
        let max_batch_duration = Duration::from_secs(
            execution
                .get("max_batch_seconds")
                .and_then(Value::as_u64)
                .unwrap_or(max_batch_duration.as_secs()),
        );
        let schedule_interval_seconds = execution
            .get("schedule_interval_seconds")
            .and_then(Value::as_u64)
            .unwrap_or(schedule_interval_seconds);
        let mut context = JobContext::with_deadline(
            id.clone(),
            lease_id.map(str::to_owned),
            payload,
            checkpoint,
            batch_size,
            schedule_interval_seconds,
            max_batch_duration,
        );
        context.execution_config = execution;
        let outcome = handler.execute(context);
        if service.is_cancel_requested(&id).unwrap_or(false) {
            log::info!(
                "job cancelled after batch job_id={} kind={} elapsed_ms={}",
                id,
                kind,
                started_at.elapsed().as_millis()
            );
            let _ = service.cancelled_claimed(&id, lease_id);
            return;
        }
        match outcome {
            Ok(JobStep::Continue) => {
                log::info!(
                    "job batch yielded job_id={} kind={} elapsed_ms={}",
                    id,
                    kind,
                    started_at.elapsed().as_millis()
                );
                let _ = service.requeue_claimed(&id, lease_id, None);
            }
            Ok(JobStep::Reschedule(scheduled_at)) => {
                log::info!(
                    "job rescheduled job_id={} kind={} scheduled_at={} elapsed_ms={}",
                    id,
                    kind,
                    scheduled_at,
                    started_at.elapsed().as_millis()
                );
                let _ = service.requeue_claimed(&id, lease_id, Some(scheduled_at));
            }
            Ok(JobStep::Complete(result)) => {
                log::info!(
                    "job completed job_id={} kind={} elapsed_ms={}",
                    id,
                    kind,
                    started_at.elapsed().as_millis()
                );
                let _ = service.complete_claimed(&id, lease_id, result);
            }
            Ok(JobStep::Cancel) => {
                log::info!(
                    "job cancelled job_id={} kind={} elapsed_ms={}",
                    id,
                    kind,
                    started_at.elapsed().as_millis()
                );
                let _ = service.cancelled_claimed(&id, lease_id);
            }
            Err(error) => {
                log::error!(
                    "job handler failed job_id={} kind={} error={:?} elapsed_ms={}",
                    id,
                    kind,
                    error,
                    started_at.elapsed().as_millis()
                );
                let _ = service.retry_claimed(&id, lease_id, error.to_string());
            }
        }
    }
}

#[cfg(test)]
mod heartbeat_tests {
    use super::*;
    use crate::test_support::TestDatabase;
    use serde_json::json;
    #[test]
    fn worker_accepts_extended_batch_budgets() {
        let db = TestDatabase::new();
        let mut worker = JobWorker::new(JobService::new(db.pool.clone()));
        let mut kinds = HashMap::new();
        kinds.insert("crawler".to_string(), (None, Some(600), None));
        worker.configure_batch_execution_with_kinds(10, 600, kinds);
        assert_eq!(worker.max_batch_duration, Duration::from_secs(600));
        assert_eq!(worker.kind_configs["crawler"].1, Duration::from_secs(600));
        worker.configure_batch_execution(10, 601);
        assert_eq!(worker.max_batch_duration, Duration::from_secs(600));
    }

    #[test]
    fn running_handler_keeps_lease_during_wait_then_stops_renewing() {
        let db = TestDatabase::new();
        let service = JobService::new(db.pool.clone());
        let job = service.create("test", "manual", json!({}), None).unwrap();
        service.claim_next("worker").unwrap().unwrap();
        let guard = LeaseHeartbeat::start(
            service.clone(),
            job.clone(),
            "worker".into(),
            Duration::from_millis(5),
        )
        .unwrap();
        db.pool
            .get()
            .unwrap()
            .execute("UPDATE jobs SET heartbeat_at=0 WHERE id=?1", [&job])
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while service.get(&job).unwrap().unwrap().heartbeat_at == Some(0)
            && Instant::now() < deadline
        {
            thread::sleep(Duration::from_millis(5));
        }
        assert!(service.get(&job).unwrap().unwrap().heartbeat_at.unwrap() > 0);
        assert_eq!(service.recover_stale(60).unwrap(), 0);
        assert!(!service.heartbeat_claimed(&job, "other-worker").unwrap());
        drop(guard);
        db.pool
            .get()
            .unwrap()
            .execute("UPDATE jobs SET heartbeat_at=0 WHERE id=?1", [&job])
            .unwrap();
        assert_eq!(service.recover_stale(60).unwrap(), 1);
        service.claim_next("replacement").unwrap().unwrap();
        assert!(!service.heartbeat_claimed(&job, "worker").unwrap());
        assert!(service.heartbeat_claimed(&job, "replacement").unwrap());
        service
            .complete_claimed(&job, Some("replacement"), json!({}))
            .unwrap();
        assert!(!service.heartbeat_claimed(&job, "replacement").unwrap());
    }
    #[test]
    fn a_request_finishing_after_batch_budget_can_reschedule_without_failure() {
        struct SlowRequest;
        impl JobHandler for SlowRequest {
            fn kind(&self) -> &'static str {
                "slow-test"
            }
            fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
                thread::sleep(Duration::from_millis(1100));
                assert!(context.should_yield());
                Ok(JobStep::Reschedule(chrono::Utc::now().timestamp() + 3600))
            }
        }
        let db = TestDatabase::new();
        let service = JobService::new(db.pool.clone());
        let id = service
            .create("slow-test", "periodic", json!({}), None)
            .unwrap();
        service
            .set_execution_config(&id, json!({"batch_size":10,"max_batch_seconds":1}))
            .unwrap();
        service.claim_next("worker").unwrap().unwrap();
        let mut handlers: HashMap<&'static str, Arc<dyn JobHandler>> = HashMap::new();
        handlers.insert("slow-test", Arc::new(SlowRequest));
        JobWorker::execute_claimed_inner(
            &service,
            &handlers,
            id.clone(),
            "slow-test".into(),
            json!({}),
            json!({}),
            10,
            Duration::from_millis(1),
            3600,
            Some("worker"),
        );
        let saved = service.get(&id).unwrap().unwrap();
        assert_eq!(saved.status, "queued");
        assert_eq!(saved.retry_count, 0);
        assert!(saved.error.is_none());
        assert!(saved.scheduled_at.unwrap() > chrono::Utc::now().timestamp());
    }
}
