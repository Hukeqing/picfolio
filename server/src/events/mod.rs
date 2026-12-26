//! One transactional event queue for domain notifications and recoverable Hook work.
use crate::common::{env::EventConfig, response::KError};
use crate::db::DbPool;
use crate::service::job_service::JobService;
use crate::worker::{JobContext, JobHandler, JobStep};
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
#[cfg(test)]
use std::sync::Mutex;
use std::{
    future::Future,
    panic::{AssertUnwindSafe, catch_unwind},
    pin::Pin,
    sync::Arc,
};
use uuid::Uuid;
pub mod changes;
const MAX_HOOKS: usize = 64;
pub const MAX_ITEMS: usize = 256;
pub const JOB_ID: &str = "periodic-dispatch-events-0";
pub const JOB_KIND: &str = "dispatch_events";
fn error(e: impl std::fmt::Display) -> KError {
    KError::InternalServerError(format!("Event storage: {e}"))
}
pub(crate) fn now_ms() -> i64 {
    chrono::Utc::now().timestamp_millis()
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EventKind {
    ItemTagsChanged,
    ItemsImported,
    ThumbnailGenerated,
    ChannelSendRequested,
    ChannelCommandReceived,
    ChannelPlatformNoticeReceived,
}
impl EventKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ItemTagsChanged => "item_tags_changed",
            Self::ItemsImported => "items_imported",
            Self::ThumbnailGenerated => "thumbnail_generated",
            Self::ChannelSendRequested => "channel_send_requested",
            Self::ChannelCommandReceived => "channel_command_received",
            Self::ChannelPlatformNoticeReceived => "channel_platform_notice_received",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImportOutcome {
    Created,
    Reused,
    Restored,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ImportedItem {
    pub item_id: i64,
    pub outcome: ImportOutcome,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum EventPayload {
    ItemTagsChanged(Vec<i64>),
    ItemsImported(Vec<ImportedItem>),
    ThumbnailGenerated(Vec<i64>),
    ChannelSendRequested(crate::channels::SendRequest),
    ChannelCommandReceived(crate::channels::Command),
    ChannelPlatformNoticeReceived(crate::channels::Notice),
}
impl EventPayload {
    pub fn kind(&self) -> EventKind {
        match self {
            Self::ItemTagsChanged(_) => EventKind::ItemTagsChanged,
            Self::ItemsImported(_) => EventKind::ItemsImported,
            Self::ThumbnailGenerated(_) => EventKind::ThumbnailGenerated,
            Self::ChannelSendRequested(_) => EventKind::ChannelSendRequested,
            Self::ChannelCommandReceived(_) => EventKind::ChannelCommandReceived,
            Self::ChannelPlatformNoticeReceived(_) => EventKind::ChannelPlatformNoticeReceived,
        }
    }
    fn len(&self) -> usize {
        match self {
            Self::ItemTagsChanged(v) => v.len(),
            Self::ItemsImported(v) => v.len(),
            Self::ThumbnailGenerated(v) => v.len(),
            _ => 1,
        }
    }
}
#[derive(Clone, Debug)]
pub struct Event {
    pub id: Uuid,
    pub operation_id: Uuid,
    // Part of the event context contract, available to future consumers.
    #[allow(dead_code)]
    pub occurred_at: i64,
    pub actor_id: i32,
    pub payload: EventPayload,
}
pub enum HookResult {
    Succeeded,
    Skipped(&'static str),
    Retryable(&'static str),
    PermanentFailure(&'static str),
    Continue(i64),
    Defer(i64, &'static str),
    Suspend(&'static str),
}
type Handler = Box<dyn Fn(&Event, &EventContext) -> HookResult + Send + Sync + 'static>;
struct Hook {
    name: &'static str,
    kind: EventKind,
    handler: Handler,
}
pub struct EventSystem {
    hooks: Vec<Hook>,
    config: EventConfig,
}
impl Default for EventSystem {
    fn default() -> Self {
        Self::new(EventConfig::default())
    }
}
impl EventSystem {
    pub fn new(config: EventConfig) -> Self {
        Self {
            hooks: vec![],
            config,
        }
    }
    #[cfg(test)]
    pub fn register(
        &mut self,
        name: &'static str,
        kind: EventKind,
        handler: impl Fn(&Event) -> HookResult + Send + 'static,
    ) -> Result<(), &'static str> {
        let handler = Mutex::new(handler);
        self.register_context(name, kind, move |e, _| {
            let h = handler.lock().unwrap_or_else(|e| e.into_inner());
            h(e)
        })
    }
    pub fn register_context(
        &mut self,
        name: &'static str,
        kind: EventKind,
        handler: impl Fn(&Event, &EventContext) -> HookResult + Send + Sync + 'static,
    ) -> Result<(), &'static str> {
        if name.is_empty()
            || name.len() > 64
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            || self.hooks.len() >= MAX_HOOKS
            || self.hooks.iter().any(|h| h.name == name)
        {
            return Err("invalid, duplicate or excessive event Hook");
        }
        self.hooks.push(Hook {
            name,
            kind,
            handler: Box::new(handler),
        });
        Ok(())
    }
    pub fn register_async<F>(
        &mut self,
        name: &'static str,
        kind: EventKind,
        handler: F,
    ) -> Result<(), &'static str>
    where
        F: Fn(Event, EventContext) -> Pin<Box<dyn Future<Output = HookResult> + Send>>
            + Send
            + Sync
            + 'static,
    {
        let runtime = tokio::runtime::Handle::current();
        self.register_context(name, kind, move |e, c| {
            runtime.block_on(handler(e.clone(), c.clone()))
        })
    }
    pub fn build(self, jobs: JobService) -> Result<EventPublisher, KError> {
        self.config.validate().map_err(error)?;
        Ok(EventPublisher {
            hooks: Arc::new(self.hooks),
            config: self.config,
            jobs: Some(jobs),
        })
    }
}
#[derive(Clone, Default)]
pub struct EventPublisher {
    hooks: Arc<Vec<Hook>>,
    config: EventConfig,
    jobs: Option<JobService>,
}
#[derive(Default)]
pub struct EventOptions {
    pub trigger_at: Option<i64>,
    pub parent_event_id: Option<String>,
    pub dedupe_key: Option<String>,
    pub expires_at: Option<i64>,
    pub retain: bool,
}
impl EventPublisher {
    pub fn has_subscribers(&self, kind: EventKind) -> bool {
        self.hooks.iter().any(|h| h.kind == kind)
    }
    pub fn record_tx(
        &self,
        conn: &Connection,
        operation: Uuid,
        actor: i32,
        payload: EventPayload,
    ) -> Result<(), KError> {
        self.enqueue_tx(conn, operation, actor, payload, EventOptions::default())
            .map(|_| ())
    }
    pub fn enqueue_tx(
        &self,
        conn: &Connection,
        operation: Uuid,
        actor: i32,
        payload: EventPayload,
        options: EventOptions,
    ) -> Result<Option<String>, KError> {
        if !self.has_subscribers(payload.kind()) {
            return Ok(None);
        }
        if conn.is_autocommit() {
            return Err(error("event requires business transaction"));
        }
        if payload.len() == 0 || payload.len() > MAX_ITEMS {
            return Err(error("invalid payload size"));
        }
        let now = now_ms();
        let due = options
            .trigger_at
            .unwrap_or(now + self.config.delay_ms as i64);
        let consumers: Vec<_> = self
            .hooks
            .iter()
            .filter(|h| h.kind == payload.kind())
            .map(|h| Consumer {
                key: h.name.into(),
                status: ConsumerStatus::Pending,
                attempt_count: 0,
                next_attempt_at: due,
                last_error_code: None,
                fault_retry_count: Some(0),
                progress: Value::Null,
                result: Value::Null,
            })
            .collect();
        let json = serde_json::to_string(&payload)?;
        let cs = serde_json::to_string(&consumers)?;
        if json.len() > 65536
            || cs.len() > 32768
            || options.dedupe_key.as_ref().is_some_and(|k| k.len() > 512)
        {
            return Err(error("event size limit"));
        }
        let id = Uuid::new_v4().to_string();
        let inserted=conn.execute("INSERT INTO internal_events (id,operation_id,kind,actor_id,payload_json,occurred_at,trigger_at,next_attempt_at,status,max_retries,consumers_json,created_at,updated_at,parent_event_id,dedupe_key,expires_at,retain) VALUES (?1,?2,?3,?4,?5,?6,?7,?7,'pending',?8,?9,?6,?6,?10,?11,?12,?13) ON CONFLICT(dedupe_key) DO NOTHING",params![id,operation.to_string(),payload.kind().as_str(),actor,json,now,due,self.config.max_retries,cs,options.parent_event_id,options.dedupe_key,options.expires_at,options.retain]).map_err(error)?;
        if inserted == 1 {
            schedule_dispatch_tx(conn, (due + 999) / 1000)?;
            Ok(Some(id))
        } else {
            Ok(None)
        }
    }
    pub fn wake(&self) {
        if let Some(jobs) = &self.jobs {
            jobs.wake_workers();
        }
    }
}
pub(crate) fn schedule_dispatch_tx(conn: &Connection, due: i64) -> Result<(), KError> {
    conn.execute("INSERT OR IGNORE INTO jobs (id,kind,status,trigger_type,payload,max_retries,scheduled_at,created_at) VALUES (?1,?2,'queued','periodic','{\"version\":1}',3,?3,?4)",params![JOB_ID,JOB_KIND,due,chrono::Utc::now().timestamp()]).map_err(error)?;
    conn.execute("UPDATE jobs SET scheduled_at=MIN(COALESCE(scheduled_at,?1),?1) WHERE id=?2 AND status IN ('queued','retrying')",params![due,JOB_ID]).map_err(error)?;
    Ok(())
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ConsumerStatus {
    Pending,
    Running,
    Waiting,
    Succeeded,
    Skipped,
    Failed,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Consumer {
    pub key: String,
    pub status: ConsumerStatus,
    pub attempt_count: u32,
    pub next_attempt_at: i64,
    pub last_error_code: Option<String>,
    #[serde(default)]
    pub fault_retry_count: Option<u32>,
    #[serde(default)]
    pub progress: Value,
    #[serde(default)]
    pub result: Value,
}
impl Consumer {
    fn active(&self) -> bool {
        matches!(
            self.status,
            ConsumerStatus::Pending | ConsumerStatus::Running | ConsumerStatus::Waiting
        )
    }
}
struct StoredEvent {
    id: String,
    operation: String,
    actor: i32,
    occurred: i64,
    kind: String,
    payload: String,
    version: i64,
    max_retries: u32,
    consumers: Vec<Consumer>,
    expires: Option<i64>,
    execution_version: i64,
}
#[derive(Clone)]
pub struct EventContext {
    pub db: DbPool,
    pub publisher: EventPublisher,
    pub event_id: String,
    pub consumer_key: String,
    lease: String,
    version: i64,
    pub interrupted: bool,
    pub expires_at: Option<i64>,
    pub execution_config: Value,
}
impl EventContext {
    pub fn transaction<T>(
        &self,
        f: impl FnOnce(&Connection) -> Result<T, KError>,
    ) -> Result<T, KError> {
        let mut c = self.db.get().map_err(error)?;
        let tx = crate::db::timing::immediate(&mut c).map_err(error)?;
        self.check(&tx)?;
        let value = f(&tx)?;
        tx.commit().map_err(error)?;
        self.publisher.wake();
        Ok(value)
    }
    /// Rebuild from the original cursor on every conflict. Only the last,
    /// single-step attempt takes the writer lock before preparation.
    pub(crate) fn plan_transaction<P>(
        &self,
        prepare: impl Fn(&Connection, usize) -> Result<P, KError>,
        mut apply: impl FnMut(&Connection, P) -> Result<(), KError>,
    ) -> Result<(), KError> {
        for limit in [8, 2] {
            if self.try_plan(|tx| prepare(tx, limit), &mut apply)? {
                return Ok(());
            }
        }
        log::warn!(
            "event_plan_conflict event_id={} attempts=2 fallback_steps=1",
            self.event_id
        );
        self.transaction(|tx| apply(tx, prepare(tx, 1)?))
    }

    /// Prepare on a read snapshot, then atomically persist the plan and cursor.
    /// The prepare callback must have no side effects: another writer can make
    /// this snapshot obsolete, in which case the consumer resumes unchanged.
    fn try_plan<P>(
        &self,
        prepare: impl FnOnce(&Connection) -> Result<P, KError>,
        apply: impl FnOnce(&Connection, P) -> Result<(), KError>,
    ) -> Result<bool, KError> {
        let mut c = self.db.get().map_err(error)?;
        let tx = c.transaction().map_err(error)?;
        self.check(&tx)?;
        let plan = prepare(&tx)?;
        // Upgrade the SAME snapshot. A separate BEGIN IMMEDIATE would allow
        // stale permissions, changed tags or a deleted item to slip through.
        match tx.execute(
            "UPDATE internal_events SET updated_at=?1 WHERE id=?2 AND status='processing' AND lease_id=?3 AND version=?4",
            params![now_ms(), self.event_id, self.lease, self.version],
        ) {
            Ok(1) => {}
            Ok(_) => return Err(KError::Conflict("Event execution changed".into())),
            Err(e) if e.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) => return Ok(false),
            Err(e) => return Err(error(e)),
        }
        let tx = crate::db::timing::WriteTx::acquired(tx);
        self.check(&tx)?;
        apply(&tx, plan)?;
        tx.commit().map_err(error)?;
        self.publisher.wake();
        Ok(true)
    }

    pub fn check(&self, c: &Connection) -> Result<(), KError> {
        EventDispatcher::fenced(c, &self.lease)?;
        let valid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM internal_events WHERE id=?1 AND status='processing' AND lease_id=?2 AND version=?3)",params![self.event_id,self.lease,self.version],|r|r.get(0)).map_err(error)?;
        if valid {
            Ok(())
        } else {
            Err(KError::Conflict("Event execution changed".into()))
        }
    }
    pub fn load<T: DeserializeOwned + Default>(&self) -> Result<T, KError> {
        let c = self.db.get().map_err(error)?;
        let cs = read_consumers(&c, &self.event_id)?;
        let v = &cs
            .iter()
            .find(|c| c.key == self.consumer_key)
            .ok_or_else(|| error("consumer missing"))?
            .progress;
        if v.is_null() {
            Ok(T::default())
        } else {
            serde_json::from_value(v.clone()).map_err(Into::into)
        }
    }
    pub fn save(&self, c: &Connection, progress: Value, result: Value) -> Result<(), KError> {
        self.check(c)?;
        let mut cs = read_consumers(c, &self.event_id)?;
        let entry = cs
            .iter_mut()
            .find(|c| c.key == self.consumer_key)
            .ok_or_else(|| error("consumer missing"))?;
        entry.progress = progress;
        entry.result = result;
        let json = serde_json::to_string(&cs)?;
        if json.len() > 32768 {
            return Err(error("Hook progress too large"));
        }
        c.execute(
            "UPDATE internal_events SET consumers_json=?1,updated_at=?2 WHERE id=?3",
            params![json, now_ms(), self.event_id],
        )
        .map_err(error)?;
        Ok(())
    }
}
fn read_consumers(c: &Connection, id: &str) -> Result<Vec<Consumer>, KError> {
    let json: String = c
        .query_row(
            "SELECT consumers_json FROM internal_events WHERE id=?1",
            [id],
            |r| r.get(0),
        )
        .map_err(error)?;
    serde_json::from_str(&json).map_err(Into::into)
}
pub struct EventDispatcher {
    pub publisher: EventPublisher,
    pub db: DbPool,
}
impl EventDispatcher {
    pub fn ensure_job(&self) -> Result<(), KError> {
        let mut c = self.db.get().map_err(error)?;
        let tx = crate::db::timing::immediate(&mut c).map_err(error)?;
        schedule_dispatch_tx(&tx, chrono::Utc::now().timestamp())?;
        tx.execute("UPDATE jobs SET status='queued',retry_count=0,error=NULL,worker_id=NULL,heartbeat_at=NULL,scheduled_at=?1,finished_at=NULL WHERE id=?2 AND status IN ('failed','succeeded','cancelled')",params![chrono::Utc::now().timestamp(),JOB_ID]).map_err(error)?;
        tx.commit().map_err(error)?;
        self.publisher.wake();
        Ok(())
    }
    fn fenced(c: &Connection, lease: &str) -> Result<(), KError> {
        let valid:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM jobs WHERE id=?1 AND kind=?2 AND status='running' AND worker_id=?3)",params![JOB_ID,JOB_KIND,lease],|r|r.get(0)).map_err(error)?;
        if valid {
            Ok(())
        } else {
            Err(KError::Conflict("Event job lease expired".into()))
        }
    }
    fn recover(&self, lease: &str) -> Result<(), KError> {
        let mut c = self.db.get().map_err(error)?;
        let tx = crate::db::timing::immediate(&mut c).map_err(error)?;
        Self::fenced(&tx, lease)?;
        tx.execute("UPDATE internal_events SET status='retrying',lease_id=NULL,version=version+1,updated_at=?1 WHERE status='processing' AND (lease_id IS NULL OR lease_id!=?2)",params![now_ms(),lease]).map_err(error)?;
        tx.commit().map_err(error)
    }
    fn claim(&self, lease: &str) -> Result<Option<StoredEvent>, KError> {
        let mut c = self.db.get().map_err(error)?;
        let tx = crate::db::timing::immediate(&mut c).map_err(error)?;
        Self::fenced(&tx, lease)?;
        let raw=tx.query_row("SELECT id,operation_id,actor_id,occurred_at,kind,payload_json,schema_version,max_retries,consumers_json,expires_at,version FROM internal_events WHERE status IN ('pending','retrying','waiting') AND next_attempt_at<=?1 ORDER BY next_attempt_at,id LIMIT 1",[now_ms()],|r|Ok((r.get::<_,String>(0)?,r.get::<_,String>(1)?,r.get::<_,i32>(2)?,r.get::<_,i64>(3)?,r.get::<_,String>(4)?,r.get::<_,String>(5)?,r.get::<_,i64>(6)?,r.get::<_,u32>(7)?,r.get::<_,String>(8)?,r.get::<_,Option<i64>>(9)?,r.get::<_,i64>(10)?))).optional().map_err(error)?;
        let Some((
            id,
            operation,
            actor,
            occurred,
            kind,
            payload,
            version,
            max_retries,
            json,
            expires,
            execution_version,
        )) = raw
        else {
            return Ok(None);
        };
        let consumers = match serde_json::from_str::<Vec<Consumer>>(&json) {
            Ok(cs) if !cs.is_empty() && cs.len() <= MAX_HOOKS => cs,
            _ => {
                tx.execute("UPDATE internal_events SET status='failed',last_error_code='invalid_consumer_state',next_attempt_at=NULL,finished_at=?1,updated_at=?1 WHERE id=?2",params![now_ms(),id]).map_err(error)?;
                tx.commit().map_err(error)?;
                return Ok(None);
            }
        };
        tx.execute("UPDATE internal_events SET status='processing',lease_id=?1,version=version+1,updated_at=?2 WHERE id=?3",params![lease,now_ms(),id]).map_err(error)?;
        tx.commit().map_err(error)?;
        Ok(Some(StoredEvent {
            id,
            operation,
            actor,
            occurred,
            kind,
            payload,
            version,
            max_retries,
            consumers,
            expires,
            execution_version: execution_version + 1,
        }))
    }
    fn save_progress(&self, e: &StoredEvent, lease: &str) -> Result<(), KError> {
        let mut c = self.db.get().map_err(error)?;
        let tx = crate::db::timing::immediate(&mut c).map_err(error)?;
        Self::fenced(&tx, lease)?;
        let json = serde_json::to_string(&e.consumers)?;
        if json.len() > 32768 {
            return Err(error("Hook progress too large"));
        }
        let retries = e
            .consumers
            .iter()
            .map(|c| {
                c.fault_retry_count
                    .unwrap_or(c.attempt_count.saturating_sub(1))
            })
            .max()
            .unwrap_or(0);
        let code = e
            .consumers
            .iter()
            .rev()
            .find_map(|c| c.last_error_code.as_deref());
        let n=tx.execute("UPDATE internal_events SET consumers_json=?1,retry_count=?2,last_error_code=?3,updated_at=?4 WHERE id=?5 AND status='processing' AND lease_id=?6 AND version=?7",params![json,retries,code,now_ms(),e.id,lease,e.execution_version]).map_err(error)?;
        if n != 1 {
            return Err(KError::Conflict("Event ownership changed".into()));
        }
        tx.commit().map_err(error)
    }
    fn finish(&self, e: &StoredEvent, lease: &str) -> Result<(), KError> {
        self.save_progress(e, lease)?;
        let active: Vec<_> = e.consumers.iter().filter(|c| c.active()).collect();
        let next = active
            .iter()
            .filter(|c| c.status != ConsumerStatus::Waiting)
            .map(|c| c.next_attempt_at)
            .min();
        let waiting = !active.is_empty() && next.is_none();
        let next = if waiting {
            e.expires.filter(|at| *at > now_ms())
        } else {
            next
        };
        let status = if waiting {
            "waiting"
        } else if !active.is_empty() {
            "retrying"
        } else if e
            .consumers
            .iter()
            .any(|c| c.status == ConsumerStatus::Failed)
        {
            "failed"
        } else if e
            .consumers
            .iter()
            .any(|c| c.status == ConsumerStatus::Succeeded)
        {
            "succeeded"
        } else {
            "skipped"
        };
        let mut c = self.db.get().map_err(error)?;
        let tx = crate::db::timing::immediate(&mut c).map_err(error)?;
        Self::fenced(&tx, lease)?;
        let n=tx.execute("UPDATE internal_events SET status=?1,next_attempt_at=?2,finished_at=?3,lease_id=NULL WHERE id=?4 AND lease_id=?5 AND version=?6 AND status='processing'",params![status,next,if active.is_empty(){Some(now_ms())}else{None},e.id,lease,e.execution_version]).map_err(error)?;
        if n != 1 {
            return Err(KError::Conflict("Event ownership changed".into()));
        }
        tx.commit().map_err(error)
    }
    fn process(
        &self,
        mut stored: StoredEvent,
        lease: &str,
        execution_config: &Value,
    ) -> Result<(), KError> {
        let event = if stored.version == 1 {
            Uuid::parse_str(&stored.id)
                .ok()
                .zip(Uuid::parse_str(&stored.operation).ok())
                .zip(serde_json::from_str::<EventPayload>(&stored.payload).ok())
                .and_then(|((id, operation_id), payload)| {
                    (payload.kind().as_str() == stored.kind
                        && payload.len() > 0
                        && payload.len() <= MAX_ITEMS)
                        .then_some(Event {
                            id,
                            operation_id,
                            actor_id: stored.actor,
                            occurred_at: stored.occurred,
                            payload,
                        })
                })
        } else {
            None
        };
        for index in 0..stored.consumers.len() {
            if !stored.consumers[index].active() {
                continue;
            }
            let expired = stored.expires.is_some_and(|at| at <= now_ms());
            if stored.consumers[index].status == ConsumerStatus::Waiting && !expired {
                continue;
            }
            if stored.consumers[index].next_attempt_at > now_ms() && !expired {
                continue;
            }
            let interrupted = stored.consumers[index].status == ConsumerStatus::Running;
            let previous = stored.consumers[index]
                .fault_retry_count
                .unwrap_or(stored.consumers[index].attempt_count.saturating_sub(1));
            stored.consumers[index].fault_retry_count = Some(previous);
            let network = event
                .as_ref()
                .is_some_and(|e| e.payload.kind() == EventKind::ChannelSendRequested);
            if interrupted
                && !network
                && stored.consumers[index].attempt_count > 0
                && previous >= stored.max_retries
            {
                stored.consumers[index].status = ConsumerStatus::Failed;
                stored.consumers[index].last_error_code = Some("attempts_exhausted".into());
                self.save_progress(&stored, lease)?;
                continue;
            }
            if interrupted && !network {
                stored.consumers[index].fault_retry_count = Some(previous + 1);
            }
            let result = if let Some(event) = &event {
                if let Some(hook) = self.publisher.hooks.iter().find(|h| {
                    h.name == stored.consumers[index].key && h.kind == event.payload.kind()
                }) {
                    stored.consumers[index].attempt_count += 1;
                    stored.consumers[index].status = ConsumerStatus::Running;
                    self.save_progress(&stored, lease)?;
                    let ctx = EventContext {
                        db: self.db.clone(),
                        publisher: self.publisher.clone(),
                        event_id: stored.id.clone(),
                        consumer_key: hook.name.into(),
                        lease: lease.into(),
                        version: stored.execution_version,
                        interrupted,
                        expires_at: stored.expires,
                        execution_config: execution_config.clone(),
                    };
                    let result = if expired && !network {
                        HookResult::Skipped("expired")
                    } else {
                        catch_unwind(AssertUnwindSafe(|| (hook.handler)(event, &ctx)))
                            .unwrap_or(HookResult::Retryable("hook_panic"))
                    };
                    let c = self.db.get().map_err(error)?;
                    ctx.check(&c)?;
                    let saved = read_consumers(&c, &stored.id)?;
                    stored.consumers[index].progress = saved[index].progress.clone();
                    stored.consumers[index].result = saved[index].result.clone();
                    result
                } else {
                    HookResult::PermanentFailure("consumer_unavailable")
                }
            } else {
                HookResult::PermanentFailure("unsupported_event")
            };
            let c = &mut stored.consumers[index];
            match result {
                HookResult::Succeeded => {
                    c.status = ConsumerStatus::Succeeded;
                    c.last_error_code = None;
                }
                HookResult::Skipped(code) => {
                    c.status = ConsumerStatus::Skipped;
                    c.last_error_code = Some(safe_code(code));
                }
                HookResult::PermanentFailure(code) => {
                    c.status = ConsumerStatus::Failed;
                    c.last_error_code = Some(safe_code(code));
                }
                HookResult::Retryable(code) => {
                    c.last_error_code = Some(safe_code(code));
                    let n = c.fault_retry_count.unwrap_or(0);
                    if n >= stored.max_retries {
                        c.status = ConsumerStatus::Failed;
                    } else {
                        c.fault_retry_count = Some(n + 1);
                        c.status = ConsumerStatus::Pending;
                        c.next_attempt_at = now_ms() + retry_delay_ms(n + 1);
                    }
                }
                HookResult::Continue(at) => {
                    c.status = ConsumerStatus::Pending;
                    c.next_attempt_at = at.max(now_ms() + 1);
                    c.last_error_code = None;
                }
                HookResult::Defer(at, code) => {
                    c.status = ConsumerStatus::Pending;
                    c.next_attempt_at = at.max(now_ms() + 100);
                    c.last_error_code = Some(safe_code(code));
                }
                HookResult::Suspend(code) => {
                    c.status = ConsumerStatus::Waiting;
                    c.last_error_code = Some(safe_code(code));
                }
            }
            self.save_progress(&stored, lease)?;
        }
        self.finish(&stored, lease)
    }
    fn clean(&self, lease: &str) -> Result<(), KError> {
        let mut c = self.db.get().map_err(error)?;
        // Locate retention candidates without reserving the sole writer. Recheck
        // eligibility in the fenced write transaction, limited to these IDs.
        const EXPIRED: &str = "retain=0 AND status IN ('succeeded','skipped','failed')
            AND finished_at < CASE WHEN status='failed' THEN ?1 ELSE ?2 END";
        const ARCHIVE: &str = "retain=1 AND status IN ('succeeded','skipped','failed','waiting')
            AND COALESCE(finished_at,created_at) < ?1 AND kind='channel_send_requested'
            AND COALESCE(json_extract(payload_json,'$.ChannelSendRequested.archived'),0)=0";
        let now = now_ms();
        let failed = now - self.publisher.config.failed_retention_days as i64 * 86400000;
        let terminal = now - self.publisher.config.terminal_retention_days as i64 * 86400000;
        let archive = now - 90 * 86400000_i64;
        let expired_ids: String = c
            .query_row(
                &format!(
                    "SELECT json_group_array(id) FROM (SELECT id FROM internal_events
                WHERE finished_at < max(?1,?2) AND {EXPIRED} ORDER BY finished_at,id LIMIT 200)"
                ),
                [failed, terminal],
                |r| r.get(0),
            )
            .map_err(error)?;
        let archive_ids: String = c.query_row(
            &format!("SELECT json_group_array(id) FROM (SELECT id FROM internal_events WHERE {ARCHIVE} LIMIT 100)"),
            [archive], |r|r.get(0)).map_err(error)?;
        if expired_ids == "[]" && archive_ids == "[]" {
            return Ok(());
        }
        let tx = crate::db::timing::immediate(&mut c).map_err(error)?;
        Self::fenced(&tx, lease)?;
        if expired_ids != "[]" {
            tx.execute(&format!("DELETE FROM internal_events WHERE id IN (SELECT value FROM json_each(?3)) AND {EXPIRED}"),
                params![failed, terminal, expired_ids]).map_err(error)?;
        }
        if archive_ids != "[]" {
            tx.execute(&format!("UPDATE internal_events SET
                payload_json=json_set(payload_json,'$.ChannelSendRequested.text','','$.ChannelSendRequested.archived',json('true')),
                consumers_json=json_set(consumers_json,'$[0].progress.parts',COALESCE(
                    (SELECT json_group_array(json_remove(value,'$.text')) FROM json_each(consumers_json,'$[0].progress.parts')),json('[]')))
                WHERE id IN (SELECT value FROM json_each(?2)) AND {ARCHIVE}"),
                params![archive,archive_ids]).map_err(error)?;
        }
        tx.commit().map_err(error)
    }
}
impl JobHandler for EventDispatcher {
    fn kind(&self) -> &'static str {
        JOB_KIND
    }
    fn execute(&self, context: JobContext) -> Result<JobStep, KError> {
        let lease = context
            .lease_id
            .as_deref()
            .ok_or_else(|| error("dispatch requires job lease"))?;
        if context.job_id != JOB_ID
            || context.payload.get("version").and_then(Value::as_u64) != Some(1)
        {
            return Err(error("invalid dispatch job"));
        }
        self.recover(lease)?;
        self.clean(lease)?;
        let mut processed = 0;
        while processed < context.batch_size && !context.should_yield() {
            let Some(first) = self.claim(lease)? else {
                break;
            };
            let second = if processed + 1 < context.batch_size {
                self.claim(lease)?
            } else {
                None
            };
            let n = if second.is_some() { 2 } else { 1 };
            let results = std::thread::scope(|scope| {
                let a = scope.spawn(|| self.process(first, lease, &context.execution_config));
                let b = second
                    .map(|e| scope.spawn(|| self.process(e, lease, &context.execution_config)));
                let mut r = vec![
                    a.join()
                        .unwrap_or_else(|_| Err(error("event worker panic"))),
                ];
                if let Some(b) = b {
                    r.push(
                        b.join()
                            .unwrap_or_else(|_| Err(error("event worker panic"))),
                    );
                }
                r
            });
            for result in results {
                match result {
                    Err(KError::Conflict(_)) => {}
                    other => other?,
                }
            }
            processed += n;
        }
        if let Some(j) = &self.publisher.jobs {
            j.update_checkpoint_claimed(
                JOB_ID,
                Some(lease),
                &serde_json::json!({"version":1,"processed":processed,"updated_at":now_ms()}),
                processed,
                processed,
                Some(&format!("本批处理 {processed} 条事件")),
            )?;
        }
        Ok(JobStep::Reschedule(chrono::Utc::now().timestamp() + 60))
    }
}
pub(crate) fn control_tx(
    c: &Connection,
    id: &str,
    version: i64,
    action: &str,
) -> Result<(), KError> {
    let (status, json, kind): (String, String, String) = c
        .query_row(
            "SELECT status,consumers_json,kind FROM internal_events WHERE id=?1 AND version=?2",
            params![id, version],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(error)?
        .ok_or_else(|| KError::Conflict("Event changed".into()))?;
    if !kind.starts_with("channel_") {
        return Err(KError::Forbidden);
    }
    let archived:bool=c.query_row("SELECT COALESCE(json_extract(payload_json,'$.ChannelSendRequested.archived'),0) FROM internal_events WHERE id=?1",[id],|r|r.get(0)).map_err(error)?;
    if archived && matches!(action, "retry" | "resolve_retry") {
        return Err(KError::BadRequest("执行详情已归档，不能重试原消息".into()));
    }
    let mut cs: Vec<Consumer> = serde_json::from_str(&json)?;
    match action {
        "cancel" => {
            if status == "succeeded" || status == "skipped" {
                return Err(KError::BadRequest("Event already finished".into()));
            }
            for c in &mut cs {
                if c.active() {
                    c.status = ConsumerStatus::Skipped;
                    c.last_error_code = Some("cancelled".into());
                }
            }
        }
        "retry" | "resolve_retry" => {
            if !matches!(status.as_str(), "failed" | "waiting") {
                return Err(KError::BadRequest("Event is not resumable".into()));
            }
            if action == "retry"
                && cs
                    .iter()
                    .any(|c| c.last_error_code.as_deref() == Some("unknown"))
            {
                return Err(KError::BadRequest(
                    "Unknown result requires explicit decision".into(),
                ));
            }
            for c in &mut cs {
                if c.status == ConsumerStatus::Failed || c.status == ConsumerStatus::Waiting {
                    if action == "resolve_retry" {
                        if let Some(parts) =
                            c.progress.get_mut("parts").and_then(Value::as_array_mut)
                        {
                            for part in parts {
                                if part.get("state").and_then(Value::as_str) == Some("unknown") {
                                    part["state"] = Value::String("pending".into());
                                }
                            }
                        }
                    }
                    c.status = ConsumerStatus::Pending;
                    c.next_attempt_at = now_ms();
                    c.fault_retry_count = Some(0);
                    c.last_error_code = None;
                }
            }
        }
        "resolve_sent" => {
            if status != "waiting"
                || !cs
                    .iter()
                    .any(|c| c.last_error_code.as_deref() == Some("unknown"))
            {
                return Err(KError::BadRequest("No unknown result".into()));
            }
            for c in &mut cs {
                if c.status != ConsumerStatus::Waiting
                    || c.last_error_code.as_deref() != Some("unknown")
                {
                    continue;
                }
                let index = c
                    .progress
                    .get("index")
                    .and_then(Value::as_u64)
                    .and_then(|v| usize::try_from(v).ok())
                    .ok_or_else(|| KError::BadRequest("Invalid send progress".into()))?;
                let parts = c
                    .progress
                    .get_mut("parts")
                    .and_then(Value::as_array_mut)
                    .ok_or_else(|| KError::BadRequest("Invalid send progress".into()))?;
                if parts
                    .get(index)
                    .and_then(|p| p.get("state"))
                    .and_then(Value::as_str)
                    != Some("unknown")
                {
                    return Err(KError::BadRequest("Invalid unknown send step".into()));
                }
                let remaining = index + 1 < parts.len();
                if archived
                    && remaining
                    && c.result.get("cancel_requested") != Some(&Value::Bool(true))
                {
                    return Err(KError::BadRequest("执行详情已归档，不能重试原消息".into()));
                }
                parts[index]["state"] = Value::String("confirmed".into());
                c.progress["index"] = serde_json::json!(index + 1);
                let cancelled = c.result.get("cancel_requested") == Some(&Value::Bool(true));
                c.result["manually_resolved"] = Value::String("assumed_sent".into());
                c.last_error_code = None;
                c.status = if cancelled {
                    ConsumerStatus::Skipped
                } else if remaining {
                    c.next_attempt_at = now_ms();
                    ConsumerStatus::Pending
                } else {
                    ConsumerStatus::Succeeded
                };
            }
        }
        _ => return Err(KError::BadRequest("Unknown event action".into())),
    }
    let has_unconfirmed_send = cs.iter().any(|entry| {
        entry
            .progress
            .get("parts")
            .and_then(Value::as_array)
            .is_some_and(|parts| {
                parts.iter().any(|p| {
                    matches!(
                        p.get("state").and_then(Value::as_str),
                        Some("sending" | "unknown")
                    )
                })
            })
    });
    if action == "cancel" && has_unconfirmed_send {
        for entry in &mut cs {
            if let Some(parts) = entry
                .progress
                .get_mut("parts")
                .and_then(Value::as_array_mut)
            {
                for part in parts {
                    if part.get("state").and_then(Value::as_str) == Some("sending") {
                        part["state"] = Value::String("unknown".into());
                    }
                }
            }
            entry.status = ConsumerStatus::Waiting;
            entry.last_error_code = Some("unknown".into());
            entry.result["cancel_requested"] = Value::Bool(true);
        }
    }
    let resolved_pending = action == "resolve_sent" && cs.iter().any(Consumer::active);
    let resolved_cancelled =
        action == "resolve_sent" && cs.iter().all(|c| c.status == ConsumerStatus::Skipped);
    let terminal = (action == "cancel" && !has_unconfirmed_send)
        || (action == "resolve_sent" && !resolved_pending);
    let state = if action == "cancel" && has_unconfirmed_send {
        "waiting"
    } else if action == "cancel" || resolved_cancelled {
        "skipped"
    } else if terminal {
        "succeeded"
    } else {
        "retrying"
    };
    let next = if state == "retrying" {
        Some(now_ms())
    } else {
        None
    };
    let last_code = cs
        .iter()
        .rev()
        .find_map(|entry| entry.last_error_code.as_deref());
    c.execute("UPDATE internal_events SET consumers_json=?1,status=?2,next_attempt_at=?3,finished_at=?4,lease_id=NULL,version=version+1,updated_at=?5,last_error_code=?8,expires_at=CASE WHEN ?2='retrying' AND expires_at IS NOT NULL THEN ?5+86400000 ELSE expires_at END WHERE id=?6 AND version=?7",params![serde_json::to_string(&cs)?,state,next,if terminal{Some(now_ms())}else{None},now_ms(),id,version,last_code]).map_err(error)?;
    if state == "retrying" {
        schedule_dispatch_tx(c, chrono::Utc::now().timestamp())?;
    }
    Ok(())
}
fn safe_code(s: &str) -> String {
    if !s.is_empty() && s.len() <= 64 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') {
        s.into()
    } else {
        "hook_error".into()
    }
}
fn retry_delay_ms(n: u32) -> i64 {
    match n {
        1 => 5000,
        2 => 30000,
        3 => 120000,
        n => (5 * 6_i64.pow(n.saturating_sub(1).min(10))).min(3600) * 1000,
    }
}
#[cfg(test)]
pub(crate) mod tests;
