//! One global leased Job. Credentials own feed cursors; Intakes own media work.
use super::{
    connector_registry::{ConnectorRegistry, safe_error},
    external_credential_service::ExternalCredentialService,
    intake_processor::IntakeProcessor,
    intake_service::{IntakeGuard, IntakeService},
    item_service::ItemService,
    job_service::JobService,
};
use crate::{
    common::{env::AppConfig, response::KError},
    crawler::{CrawlerError, connector::FeedPage},
    db::DbPool,
    worker::JobContext,
};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    sync::Arc,
    time::{Duration, Instant},
};
pub const CRAWLER_JOB: &str = "periodic-crawler-0";
fn db_error(_: impl std::fmt::Display) -> KError {
    KError::InternalServerError("Crawler database operation failed".into())
}
fn conflict() -> KError {
    KError::Conflict("状态已变化，请刷新后重试".into())
}
fn one() -> u32 {
    1
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SyncConfig {
    pub v: u32,
    pub initial_limit: usize,
}
impl Default for SyncConfig {
    fn default() -> Self {
        Self {
            v: 1,
            initial_limit: 0,
        }
    }
}
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SyncState {
    #[serde(default = "one")]
    pub v: u32,
    pub account_key: Option<String>,
    pub verify_required: bool,
    pub initial_complete: bool,
    pub initial_seen: Vec<String>,
    pub anchors: Vec<String>,
    pub pending_head: Vec<String>,
    pub pending_page: usize,
    pub overlap_page: usize,
    pub attempt_at: Option<i64>,
    pub success_at: Option<i64>,
    pub failure_count: u32,
    pub gap_detected: bool,
    pub blocked: Option<String>,
    pub error_code: Option<String>,
    pub error: Option<String>,
    pub manual_requested: bool,
}
#[derive(Clone, Serialize)]
pub struct SyncStatus {
    pub credential_id: String,
    pub provider: String,
    pub enabled: bool,
    pub config: SyncConfig,
    pub state: SyncState,
    pub next_sync_at: Option<i64>,
    pub last_scanned_id: Option<String>,
    pub version: i64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncInput {
    pub expected_version: i64,
    pub enabled: bool,
    pub initial_limit: usize,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SyncAction {
    pub expected_version: i64,
    #[serde(default)]
    pub confirm: bool,
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Backoff {
    retry_at: i64,
    error_code: String,
}
impl Default for Backoff {
    fn default() -> Self {
        Self {
            retry_at: 0,
            error_code: String::new(),
        }
    }
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct Checkpoint {
    v: u32,
    #[serde(alias = "next_discovery_batch_at")]
    next_run_at: i64,
    #[serde(default, skip_serializing, rename = "next_download_at")]
    _legacy_download_at: Option<i64>,
    last_scan_credential_id: String,
    last_download_owner_id: i32,
    #[serde(default, skip_serializing, rename = "first_phase")]
    _legacy_first_phase: Option<bool>,
    provider_backoff: BTreeMap<String, Backoff>,
    request_revision: u64,
    last_discovered: usize,
    last_processed: usize,
    discovered_total: u64,
    processed_total: u64,
}
impl Default for Checkpoint {
    fn default() -> Self {
        Self {
            v: 2,
            next_run_at: 0,
            _legacy_download_at: None,
            last_scan_credential_id: String::new(),
            last_download_owner_id: 0,
            _legacy_first_phase: None,
            provider_backoff: BTreeMap::new(),
            request_revision: 0,
            last_discovered: 0,
            last_processed: 0,
            discovered_total: 0,
            processed_total: 0,
        }
    }
}
#[derive(Clone)]
pub struct CrawlerService {
    db: DbPool,
    credentials: ExternalCredentialService,
    registry: ConnectorRegistry,
    intakes: IntakeService,
    processor: IntakeProcessor,
    jobs: JobService,
    config: Arc<AppConfig>,
}
impl CrawlerService {
    pub fn new(
        db: DbPool,
        credentials: ExternalCredentialService,
        registry: ConnectorRegistry,
        intakes: IntakeService,
        items: ItemService,
        jobs: JobService,
        config: Arc<AppConfig>,
    ) -> Self {
        Self {
            db,
            credentials,
            registry: registry.clone(),
            intakes: intakes.clone(),
            processor: IntakeProcessor {
                connectors: registry,
                intakes,
                item_service: items,
                config: config.clone(),
            },
            jobs,
            config,
        }
    }
    pub fn ensure_job(&self) -> Result<(), KError> {
        let conn = self.db.get().map_err(db_error)?;
        let now = Utc::now().timestamp();
        conn.execute("INSERT OR IGNORE INTO jobs(id,kind,status,trigger_type,payload,checkpoint,scheduled_at,created_at) VALUES(?1,'crawler','queued','periodic','{\"v\":1}','{\"v\":2}',?2,?2)",params![CRAWLER_JOB,now]).map_err(db_error)?;
        Ok(())
    }
    pub fn status(&self, owner: i32, id: &str) -> Result<SyncStatus, KError> {
        let conn = self.db.get().map_err(db_error)?;
        read_sync(&conn, owner, id)
    }
    pub fn configure(&self, owner: i32, id: &str, input: SyncInput) -> Result<SyncStatus, KError> {
        if input.initial_limit > 1000 {
            return Err(KError::BadRequest("首次回溯数量必须为 0–1000".into()));
        }
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let current = read_sync(&tx, owner, id)?;
        if current.version != input.expected_version {
            return Err(conflict());
        }
        self.registry.get(&current.provider)?;
        if current.config.initial_limit != input.initial_limit
            && (current.state.attempt_at.is_some() || current.state.initial_complete)
        {
            return Err(KError::Conflict(
                "已经开始同步；修改首次回溯数量请重新建立基线".into(),
            ));
        }
        let cfg = SyncConfig {
            v: 1,
            initial_limit: input.initial_limit,
        };
        let now = Utc::now().timestamp();
        let due = if input.enabled && current.state.blocked.is_none() {
            Some(current.next_sync_at.unwrap_or(now))
        } else {
            None
        };
        tx.execute("UPDATE external_credentials SET sync_enabled=?1,sync_config_json=?2,next_sync_at=?3,version=version+1 WHERE id=?4",params![input.enabled,serde_json::to_string(&cfg)?,due,id]).map_err(db_error)?;
        let result = read_sync(&tx, owner, id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
    pub fn action(
        &self,
        owner: i32,
        id: &str,
        input: SyncAction,
        reset: bool,
    ) -> Result<SyncStatus, KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let current = read_sync(&tx, owner, id)?;
        if current.version != input.expected_version {
            return Err(conflict());
        }
        self.registry.get(&current.provider)?;
        if reset && !input.confirm {
            return Err(KError::BadRequest("重新建立基线需要明确确认".into()));
        }
        let now = Utc::now().timestamp();
        let mut state = current.state;
        if reset {
            state = SyncState {
                v: 1,
                ..Default::default()
            };
        } else {
            if !current.enabled {
                return Err(KError::Conflict("请先开启动态收集".into()));
            }
            if state.blocked.is_some() || state.gap_detected {
                return Err(KError::Conflict("凭据或账号状态需要先处理".into()));
            }
            let (paused, raw): (bool, String) = tx
                .query_row(
                    "SELECT paused,checkpoint FROM jobs WHERE id=?1",
                    [CRAWLER_JOB],
                    |r| Ok((r.get(0)?, r.get(1)?)),
                )
                .map_err(db_error)?;
            if paused {
                return Err(KError::Conflict("全局内容收集已暂停".into()));
            }
            let mut cp = normalize_checkpoint(parse(&raw)?)?;
            if cp
                .provider_backoff
                .get(&current.provider)
                .is_some_and(|b| b.retry_at > now)
            {
                return Err(KError::Conflict("平台正在退避，请等待下次检查".into()));
            }
            cp.next_run_at = now;
            cp.request_revision = cp.request_revision.saturating_add(1);
            tx.execute("UPDATE jobs SET checkpoint=?1,scheduled_at=CASE WHEN scheduled_at IS NULL THEN ?2 ELSE MIN(scheduled_at,?2) END WHERE id=?3",params![serde_json::to_string(&cp)?,now,CRAWLER_JOB]).map_err(db_error)?;
            state.manual_requested = true;
        }
        tx.execute("UPDATE external_credentials SET sync_state_json=?1,next_sync_at=?2,version=version+1 WHERE id=?3",params![encode_state(&state)?,current.enabled.then_some(now),id]).map_err(db_error)?;
        let result = read_sync(&tx, owner, id)?;
        tx.commit().map_err(db_error)?;
        self.jobs.wake_workers();
        Ok(result)
    }
    pub fn execute(&self, context: &JobContext) -> Result<i64, KError> {
        if context.job_id != CRAWLER_JOB || context.payload != json!({"v":1}) {
            return Err(KError::BadRequest("Invalid crawler Job identity".into()));
        }
        let lease = context.lease_id.as_deref().ok_or_else(conflict)?;
        let mut cp = normalize_checkpoint(
            serde_json::from_value(context.checkpoint.clone())
                .map_err(|_| KError::BadRequest("Invalid crawler checkpoint".into()))?,
        )?;
        let cfg: crate::common::env::CrawlerConfig = match context.execution_config.get("crawler") {
            Some(value) => serde_json::from_value(value.clone())?,
            None => self.config.crawler.clone(),
        };
        cfg.validate().map_err(KError::BadRequest)?;
        let now = Utc::now().timestamp();
        clamp_future(&mut cp.next_run_at, now, cfg.interval_seconds);
        for backoff in cp.provider_backoff.values_mut() {
            clamp_future(&mut backoff.retry_at, now, cfg.interval_seconds);
        }
        {
            let conn = self.db.get().map_err(db_error)?;
            conn.execute("UPDATE external_credentials SET next_sync_at=?1,version=version+1 WHERE sync_enabled=1 AND next_sync_at>?1",[now+cfg.interval_seconds as i64]).map_err(db_error)?;
        }
        let revision = cp.request_revision;
        let mut networks = BTreeMap::new();
        self.discover(context, lease, &mut cp, &mut networks, &cfg)?;
        // A discovered link can be parsed and staged in this same leased run.
        // No independent download timer or alternate ordering may defer this phase.
        self.download(context, lease, &mut cp, &mut networks, &cfg)?;
        cp.next_run_at = Utc::now().timestamp() + cfg.interval_seconds as i64;
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        check_lease(&tx, lease)?;
        let raw: String = tx
            .query_row(
                "SELECT checkpoint FROM jobs WHERE id=?1",
                [CRAWLER_JOB],
                |r| r.get(0),
            )
            .map_err(db_error)?;
        let latest = normalize_checkpoint(parse(&raw)?)?;
        if latest.request_revision != revision {
            cp.next_run_at = cp.next_run_at.min(latest.next_run_at);
            cp.request_revision = latest.request_revision;
        }
        let next = cp.next_run_at;
        tx.execute("UPDATE jobs SET checkpoint=?1,progress_current=NULL,progress_total=NULL,progress_message=NULL WHERE id=?2 AND worker_id=?3",params![serde_json::to_string(&cp)?,CRAWLER_JOB,lease]).map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(next)
    }
    fn discover(
        &self,
        context: &JobContext,
        lease: &str,
        cp: &mut Checkpoint,
        networks: &mut BTreeMap<String, usize>,
        cfg: &crate::common::env::CrawlerConfig,
    ) -> Result<(), KError> {
        let now = Utc::now().timestamp();
        let deadline = Instant::now() + Duration::from_secs(cfg.discovery_budget_seconds);
        let snapshots = {
            let conn = self.db.get().map_err(db_error)?;
            let mut stmt=conn.prepare("SELECT owner_user_id,id FROM external_credentials WHERE sync_enabled=1 AND next_sync_at IS NOT NULL AND next_sync_at<=?1 ORDER BY CASE WHEN id>?2 THEN 0 ELSE 1 END,id LIMIT ?3").map_err(db_error)?;
            stmt.query_map(
                params![
                    now,
                    cp.last_scan_credential_id,
                    cfg.discovery_accounts_per_run
                ],
                |r| Ok((r.get::<_, i32>(0)?, r.get::<_, String>(1)?)),
            )
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?
        };
        cp.last_discovered = 0;
        for (owner, id) in snapshots {
            if context.should_yield() || Instant::now() >= deadline {
                break;
            }
            let mut snapshot = self.status(owner, &id)?;
            if blocked(cp, &snapshot.provider, now) {
                continue;
            }
            cp.last_scan_credential_id = id.clone();
            let (_, secret) = match self.credentials.secret_by_id(owner, &id) {
                Ok(s) => s,
                Err(_) => continue,
            };
            let connector = &self.registry.get(&snapshot.provider)?.connector;
            let attempt = Utc::now().timestamp();
            snapshot.state.attempt_at = Some(attempt);
            let mut entries = Vec::new();
            let mut completed = false;
            let response = (|| -> Result<(), CrawlerError> {
                let account = connector.account(&secret)?;
                if snapshot
                    .state
                    .account_key
                    .as_ref()
                    .is_some_and(|old| old != &account)
                {
                    snapshot.state.blocked = Some("account_changed".into());
                    snapshot.state.error = Some("账号已变化，请确认重新建立同步基线".into());
                    return Ok(());
                }
                snapshot.state.account_key = Some(account);
                snapshot.state.verify_required = false;
                if snapshot.state.gap_detected {
                    return Ok(());
                }
                for index in 0..cfg.discovery_pages_per_account {
                    if index > 0 && (context.should_yield() || Instant::now() >= deadline) {
                        break;
                    }
                    // Re-read head each run; page numbers are bounded hints, never stable tokens.
                    let page = if index == 0 {
                        1
                    } else {
                        snapshot.state.pending_page.max(2)
                    };
                    let feed = connector.following(page, &secret)?;
                    let outcome = apply_page(
                        &mut snapshot.state,
                        &snapshot.config,
                        &feed,
                        page,
                        cfg.max_feed_pages,
                    );
                    entries.extend(outcome.0);
                    completed = outcome.1;
                    if completed || snapshot.state.gap_detected {
                        break;
                    }
                }
                Ok(())
            })();
            let now = Utc::now().timestamp();
            let mut next = Some(now + cfg.interval_seconds as i64);
            match response {
                Ok(()) => {
                    snapshot.state.failure_count = 0;
                    if completed {
                        snapshot.state.success_at = Some(now)
                    }
                    if snapshot.state.blocked.is_none() && !snapshot.state.gap_detected {
                        snapshot.state.error = None;
                        snapshot.state.error_code = None;
                    }
                    networks.insert(snapshot.provider.clone(), 0);
                }
                Err(error) => {
                    snapshot.state.failure_count = snapshot.state.failure_count.saturating_add(1);
                    snapshot.state.error = Some(safe_error(&error));
                    snapshot.state.error_code = Some(error.code().into());
                    if matches!(
                        error,
                        CrawlerError::AuthenticationRequired(_) | CrawlerError::UpstreamStatus(401)
                    ) {
                        snapshot.state.blocked = Some("authentication".into());
                    }
                    apply_backoff(cp, &snapshot.provider, &error, networks, cfg);
                }
            }
            if snapshot.state.blocked.is_some() || snapshot.state.gap_detected {
                next = None
            }
            snapshot.state.manual_requested = false;
            snapshot.state.v = 1;
            let mut conn = self.db.get().map_err(db_error)?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            if check_lease(&tx, lease).is_err() {
                return Err(conflict());
            }
            let fresh = read_sync(&tx, owner, &id).ok();
            if fresh
                .as_ref()
                .is_none_or(|s| s.version != snapshot.version || !s.enabled)
            {
                continue;
            }
            for e in entries {
                cp.last_discovered+=tx.execute("INSERT INTO intakes(owner_user_id,provider,source_key,source_url,origin_job_id,origin_key,metadata_json,status,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,'following_feed',?6,'queued',?7,?7) ON CONFLICT(owner_user_id,provider,source_key) DO NOTHING",params![owner,snapshot.provider,e.key,e.url,CRAWLER_JOB,json!({"title":e.title,"author_key":e.author_key,"author_name":e.author_name,"credential_id":id,"credential_account_key":snapshot.state.account_key}).to_string(),now]).map_err(db_error)?;
            }
            tx.execute("UPDATE external_credentials SET sync_state_json=?1,next_sync_at=?2,version=version+1 WHERE id=?3",params![encode_state(&snapshot.state)?,next,id]).map_err(db_error)?;
            tx.commit().map_err(db_error)?;
        }
        cp.discovered_total = cp
            .discovered_total
            .saturating_add(cp.last_discovered as u64);
        Ok(())
    }
    fn download(
        &self,
        context: &JobContext,
        lease: &str,
        cp: &mut Checkpoint,
        networks: &mut BTreeMap<String, usize>,
        cfg: &crate::common::env::CrawlerConfig,
    ) -> Result<(), KError> {
        let deadline = Instant::now() + Duration::from_secs(cfg.download_budget_seconds);
        let mut processed = Vec::new();
        let mut unavailable = Vec::<String>::new();
        while processed.len() < cfg.download_links_per_run
            && !context.should_yield()
            && Instant::now() < deadline
        {
            let now = Utc::now().timestamp();
            let providers_in_backoff: Vec<_> = cp
                .provider_backoff
                .iter()
                .filter(|(_, backoff)| backoff.retry_at > now)
                .map(|(provider, _)| provider.as_str())
                .collect();
            let rows = self
                .intakes
                .due_records(cp.last_download_owner_id, &providers_in_backoff)?;
            if let Some(local) = rows.iter().find(|row| {
                !processed.contains(&row.id)
                    && row.review_decision.as_deref() == Some("approved")
                    && row
                        .media
                        .iter()
                        .filter(|m| m.selected == Some(true))
                        .all(|m| m.status == "staged")
            }) {
                {
                    let conn = self.db.get().map_err(db_error)?;
                    check_lease(&conn, lease)?;
                }
                processed.push(local.id);
                cp.last_download_owner_id = local.owner_user_id;
                if let Some(work) = self.intakes.claim_id_if_due(local.id)? {
                    let _ = self.intakes.import_claimed(
                        work,
                        &self.config.cache_dir(),
                        &self.processor.item_service,
                    );
                }
                continue;
            }

            let mut chosen = None;
            let mut identity_changed = false;
            for row in rows {
                if processed.contains(&row.id) || blocked(cp, &row.provider, Utc::now().timestamp())
                {
                    continue;
                }
                if matches!(row.provider.as_str(), "x" | "bilibili")
                    && row.origin_key.as_deref() == Some("manual")
                {
                    chosen = Some((row, None));
                    break;
                }
                let Some(id) = row.metadata.get("credential_id").and_then(Value::as_str) else {
                    continue;
                };
                if unavailable.iter().any(|v| v == id) {
                    continue;
                }
                let Ok(mut sync) = self.status(row.owner_user_id, id) else {
                    continue;
                };
                if sync.provider != row.provider || sync.state.blocked.is_some() {
                    continue;
                }
                let Ok((mut metadata, secret)) =
                    self.credentials.secret_by_id(row.owner_user_id, id)
                else {
                    continue;
                };
                if sync.state.verify_required || sync.state.account_key.is_none() {
                    match self.registry.get(&row.provider)?.connector.account(&secret) {
                        Ok(account) => {
                            let Some(verified) =
                                self.verify_identity(row.owner_user_id, &sync, &account, lease)?
                            else {
                                unavailable.push(id.into());
                                continue;
                            };
                            sync = verified;
                            identity_changed = true;
                            if sync.state.blocked.is_some() {
                                unavailable.push(id.into());
                                continue;
                            }
                            metadata = self.credentials.get(row.owner_user_id, id)?;
                        }
                        Err(error) => {
                            unavailable.push(id.into());
                            if matches!(
                                error,
                                CrawlerError::AuthenticationRequired(_)
                                    | CrawlerError::UpstreamStatus(401)
                            ) {
                                self.block_auth(row.owner_user_id, id, metadata.version, lease)?
                            }
                            apply_backoff(cp, &row.provider, &error, networks, cfg);
                            continue;
                        }
                    }
                }
                if row
                    .metadata
                    .get("credential_account_key")
                    .and_then(Value::as_str)
                    .is_some_and(|account| sync.state.account_key.as_deref() != Some(account))
                {
                    continue;
                }
                if row.origin_key.as_deref() == Some("manual")
                    && row
                        .metadata
                        .get("credential_account_key")
                        .and_then(Value::as_str)
                        .is_none()
                {
                    let Some(account) = sync.state.account_key.as_deref() else {
                        continue;
                    };
                    if !self
                        .intakes
                        .bind_manual_account(row.id, id, metadata.version, account)?
                    {
                        continue;
                    }
                }
                chosen = Some((row, Some((metadata, secret))));
                break;
            }
            let Some((row, credentials)) = chosen else {
                // Verification may make the first window ineligible. Re-read
                // it so later candidates can be reached in this same run.
                if identity_changed {
                    continue;
                }
                break;
            };
            processed.push(row.id);
            cp.last_download_owner_id = row.owner_user_id;
            loop {
                if context.should_yield() || Instant::now() >= deadline {
                    break;
                }
                {
                    let conn = self.db.get().map_err(db_error)?;
                    check_lease(&conn, lease)?;
                }
                let Some(work) = self.intakes.claim_id_if_due(row.id)? else {
                    break;
                };
                let guard = IntakeGuard {
                    job: CRAWLER_JOB.into(),
                    lease: lease.into(),
                    credential: credentials
                        .as_ref()
                        .map(|(credential, _)| (credential.id.clone(), credential.version)),
                    state_version: work.state_version,
                };
                let secret = credentials.as_ref().map(|(_, secret)| secret.as_str());
                let outcome = self.processor.process(&work, secret, &guard);
                if outcome.stale {
                    break;
                }
                if outcome.authentication
                    && let Some((credential, _)) = &credentials
                {
                    self.block_auth(row.owner_user_id, &credential.id, credential.version, lease)?;
                    break;
                }
                if let Some(status) = outcome.status {
                    apply_backoff(
                        cp,
                        &row.provider,
                        &CrawlerError::UpstreamStatus(status),
                        networks,
                        cfg,
                    );
                    break;
                }
                if outcome.network {
                    apply_backoff(
                        cp,
                        &row.provider,
                        &CrawlerError::Transport("network".into()),
                        networks,
                        cfg,
                    );
                    break;
                }
                networks.insert(row.provider.clone(), 0);
            }
        }
        cp.last_processed = processed.len();
        cp.processed_total = cp.processed_total.saturating_add(processed.len() as u64);
        Ok(())
    }
    fn verify_identity(
        &self,
        owner: i32,
        snapshot: &SyncStatus,
        account: &str,
        lease: &str,
    ) -> Result<Option<SyncStatus>, KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        check_lease(&tx, lease)?;
        let current = read_sync(&tx, owner, &snapshot.credential_id)?;
        if current.version != snapshot.version {
            return Ok(None);
        }
        let mut state = current.state;
        if state
            .account_key
            .as_deref()
            .is_some_and(|old| old != account)
        {
            state.blocked = Some("account_changed".into());
            state.error = Some("账号已变化，请确认重新建立同步基线".into());
        } else {
            state.account_key = Some(account.into());
            state.verify_required = false;
        }
        tx.execute("UPDATE external_credentials SET sync_state_json=?1,next_sync_at=CASE WHEN ?2 THEN NULL ELSE next_sync_at END,version=version+1 WHERE id=?3",params![encode_state(&state)?,state.blocked.is_some(),snapshot.credential_id]).map_err(db_error)?;
        let updated = read_sync(&tx, owner, &snapshot.credential_id)?;
        tx.commit().map_err(db_error)?;
        Ok(Some(updated))
    }
    fn block_auth(&self, owner: i32, id: &str, version: i64, lease: &str) -> Result<(), KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        check_lease(&tx, lease)?;
        let mut s = read_sync(&tx, owner, id)?;
        if s.version != version {
            return Ok(());
        }
        s.state.blocked = Some("authentication".into());
        s.state.error = Some("登录态失效，请更新平台凭据".into());
        tx.execute("UPDATE external_credentials SET sync_state_json=?1,next_sync_at=NULL,version=version+1 WHERE id=?2",params![encode_state(&s.state)?,id]).map_err(db_error)?;
        tx.commit().map_err(db_error)
    }
}
fn normalize_checkpoint(mut cp: Checkpoint) -> Result<Checkpoint, KError> {
    if !matches!(cp.v, 1 | 2) || cp.provider_backoff.len() > 32 {
        return Err(KError::BadRequest("Unsupported crawler checkpoint".into()));
    }
    cp.v = 2;
    Ok(cp)
}
fn read_sync(conn: &Connection, owner: i32, id: &str) -> Result<SyncStatus, KError> {
    let row:Option<(String,bool,String,String,Option<i64>,i64)>=conn.query_row("SELECT provider,sync_enabled,sync_config_json,sync_state_json,next_sync_at,version FROM external_credentials WHERE owner_user_id=?1 AND id=?2",params![owner,id],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?,r.get(4)?,r.get(5)?))).optional().map_err(db_error)?;
    let (provider, enabled, config, state, next_sync_at, version) =
        row.ok_or_else(|| KError::NotFound("凭据不存在".into()))?;
    let config: SyncConfig = parse(&config)?;
    let state: SyncState = parse(&state)?;
    if config.v != 1 || state.v != 1 || config.initial_limit > 1000 {
        return Err(KError::BadRequest(
            "Unsupported synchronization state".into(),
        ));
    }
    Ok(SyncStatus {
        credential_id: id.into(),
        provider,
        enabled,
        config,
        last_scanned_id: state.anchors.first().cloned(),
        state,
        next_sync_at,
        version,
    })
}
fn parse<T: for<'a> Deserialize<'a>>(text: &str) -> Result<T, KError> {
    if text.len() > 65536 {
        return Err(KError::BadRequest("Synchronization state too large".into()));
    }
    serde_json::from_str(text)
        .map_err(|_| KError::BadRequest("Invalid synchronization state".into()))
}
fn encode_state(state: &SyncState) -> Result<String, KError> {
    let value = serde_json::to_string(state)?;
    if value.len() > 65536 {
        return Err(KError::BadRequest("Synchronization state too large".into()));
    }
    Ok(value)
}
fn check_lease(conn: &Connection, lease: &str) -> Result<(), KError> {
    let valid: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM jobs WHERE id=?1 AND status='running' AND worker_id=?2)",
            params![CRAWLER_JOB, lease],
            |r| r.get(0),
        )
        .map_err(db_error)?;
    if valid { Ok(()) } else { Err(conflict()) }
}
fn blocked(cp: &Checkpoint, provider: &str, now: i64) -> bool {
    cp.provider_backoff
        .get(provider)
        .is_some_and(|b| b.retry_at > now)
}
fn clamp_future(at: &mut i64, now: i64, interval: u64) {
    if *at > now.saturating_add(interval as i64) {
        *at = now.saturating_add(interval as i64);
        log::warn!("crawler schedule adjusted after clock change");
    }
}
fn apply_backoff(
    cp: &mut Checkpoint,
    provider: &str,
    error: &CrawlerError,
    networks: &mut BTreeMap<String, usize>,
    config: &crate::common::env::CrawlerConfig,
) {
    let count = networks.entry(provider.into()).or_default();
    if matches!(error, CrawlerError::Transport(_) | CrawlerError::Timeout) {
        *count += 1
    }
    if error.stop_batch_status().is_some() || *count >= config.network_failure_threshold {
        let delay = config.interval_seconds;
        cp.provider_backoff.insert(
            provider.into(),
            Backoff {
                retry_at: Utc::now().timestamp() + delay as i64,
                error_code: error.code().into(),
            },
        );
    }
}
/// Page hints are not a stable upstream cursor. Always re-read head; retain the
/// old committed boundary until that exact ID has been reached.
fn apply_page(
    state: &mut SyncState,
    cfg: &SyncConfig,
    feed: &FeedPage,
    page: usize,
    max_pages: usize,
) -> (Vec<crate::crawler::connector::FeedEntry>, bool) {
    let keys: Vec<_> = feed.entries.iter().map(|e| e.key.clone()).collect();
    if page == 1 {
        if !state.pending_head.is_empty() && state.pending_head != keys && state.pending_page > 2 {
            state.pending_page = 2;
            state.overlap_page = 0;
        }
        state.pending_head = keys.clone();
    }
    let boundary = state.anchors.first();
    let reached = state.initial_complete && boundary.is_some_and(|id| keys.contains(id));
    let mut entries = Vec::new();
    for e in &feed.entries {
        if state.initial_complete && boundary == Some(&e.key) {
            break;
        }
        if !e.supported {
            continue;
        }
        if state.initial_complete {
            entries.push(e.clone());
        } else if state.initial_seen.len() < cfg.initial_limit
            && !state.initial_seen.contains(&e.key)
        {
            state.initial_seen.push(e.key.clone());
            entries.push(e.clone());
        }
    }
    let initial_done = !state.initial_complete
        && (cfg.initial_limit == 0 || state.initial_seen.len() >= cfg.initial_limit || feed.last);
    let complete = initial_done
        || (state.initial_complete && (reached || (state.anchors.is_empty() && feed.last)));
    if complete {
        if !state.initial_complete && state.initial_seen.len() < cfg.initial_limit && feed.last {
            state.gap_detected = true;
            state.error = Some("可访问历史不足，已保留实际发现的链接；请确认后重新建立基线".into());
        }
        state.initial_complete = true;
        state.anchors = state.pending_head.iter().take(1).cloned().collect();
        state.initial_seen.clear();
        state.pending_head.clear();
        state.pending_page = 0;
        state.overlap_page = 0;
    } else if page >= max_pages || feed.last {
        state.gap_detected = true;
        state.error_code = Some("feed_gap".into());
        state.error = Some("未找到最后扫描作品 ID，请重新建立基线".into());
    } else if page > 1 || state.pending_page < 2 {
        state.pending_page = page + 1;
    }
    (entries, complete)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        crawler::{
            HttpResponse,
            connector::{Content, FeedEntry, ProviderDescriptor, SourceConnector},
        },
        service::external_credential_service::CreateCredential,
        test_support::TestDatabase,
    };
    use std::sync::{
        Mutex,
        atomic::{AtomicUsize, Ordering},
    };
    fn entry(key: &str) -> FeedEntry {
        FeedEntry {
            key: key.into(),
            url: format!("https://www.pixiv.net/artworks/{key}"),
            title: "Test title".into(),
            author_key: "7".into(),
            author_name: "Test author".into(),
            supported: true,
        }
    }
    fn page(keys: &[&str], last: bool) -> FeedPage {
        FeedPage {
            entries: keys.iter().map(|k| entry(k)).collect(),
            last,
        }
    }
    #[test]
    fn zero_backfill_establishes_one_id_and_incremental_stops_before_that_id() {
        let mut state = SyncState {
            v: 1,
            ..Default::default()
        };
        let cfg = SyncConfig::default();
        let (entries, done) = apply_page(&mut state, &cfg, &page(&["5", "4"], false), 1, 50);
        assert!(entries.is_empty() && done);
        assert_eq!(state.anchors, vec!["5"]);
        let (entries, done) = apply_page(&mut state, &cfg, &page(&["6", "5", "4"], false), 1, 50);
        assert!(done);
        assert_eq!(
            entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            vec!["6"]
        );
        assert_eq!(state.anchors, vec!["6"]);
        let (entries, done) = apply_page(&mut state, &cfg, &page(&["6", "5"], false), 1, 50);
        assert!(done && entries.is_empty());
    }
    #[test]
    fn last_id_can_span_batches_and_a_missing_terminal_id_does_not_advance_it() {
        let mut state = SyncState {
            v: 1,
            initial_complete: true,
            anchors: vec!["5".into()],
            ..Default::default()
        };
        let cfg = SyncConfig::default();
        assert!(!apply_page(&mut state, &cfg, &page(&["9", "8"], false), 1, 50).1);
        assert!(!apply_page(&mut state, &cfg, &page(&["7", "6"], false), 2, 50).1);
        assert_eq!(state.pending_page, 3);
        assert_eq!(state.anchors, vec!["5"]);
        assert!(!apply_page(&mut state, &cfg, &page(&["9", "8"], false), 1, 50).1);
        let (entries, done) = apply_page(&mut state, &cfg, &page(&["5", "4"], true), 3, 50);
        assert!(done && entries.is_empty());
        assert_eq!(state.anchors, vec!["9"]);
        let (_, done) = apply_page(&mut state, &cfg, &page(&["8", "7"], true), 1, 50);
        assert!(!done && state.gap_detected);
        assert_eq!(state.anchors, vec!["9"]);
    }
    #[test]
    fn initial_limit_counts_distinct_links_and_retains_pending_until_complete() {
        let mut state = SyncState {
            v: 1,
            ..Default::default()
        };
        let cfg = SyncConfig {
            v: 1,
            initial_limit: 3,
        };
        assert!(!apply_page(&mut state, &cfg, &page(&["5", "4"], false), 1, 50).1);
        assert!(
            apply_page(&mut state, &cfg, &page(&["5", "4"], false), 1, 50)
                .0
                .is_empty()
        );
        let (entries, done) = apply_page(&mut state, &cfg, &page(&["4", "3", "2"], false), 2, 50);
        assert!(done);
        assert_eq!(
            entries.iter().map(|e| e.key.as_str()).collect::<Vec<_>>(),
            vec!["3"]
        );
        assert!(state.initial_seen.is_empty());
    }
    #[test]
    fn disappearing_boundary_reports_a_gap_without_advancing_committed_cursor() {
        let mut state = SyncState {
            v: 1,
            initial_complete: true,
            anchors: vec!["old".into()],
            ..Default::default()
        };
        apply_page(
            &mut state,
            &SyncConfig::default(),
            &page(&["9"], false),
            1,
            2,
        );
        let (_, done) = apply_page(
            &mut state,
            &SyncConfig::default(),
            &page(&["8"], false),
            2,
            2,
        );
        assert!(!done && state.gap_detected);
        assert_eq!(state.anchors, vec!["old"]);
    }
    #[test]
    fn head_changes_restart_the_pending_window_without_losing_backfill_count() {
        let mut state = SyncState {
            v: 1,
            pending_page: 8,
            pending_head: vec!["9".into()],
            initial_seen: vec!["9".into()],
            ..Default::default()
        };
        apply_page(
            &mut state,
            &SyncConfig {
                v: 1,
                initial_limit: 10,
            },
            &page(&["10", "9"], false),
            1,
            50,
        );
        assert_eq!(state.pending_page, 2);
        assert_eq!(state.initial_seen, vec!["9", "10"]);
    }
    struct Fake {
        provider: &'static str,
        calls: Arc<AtomicUsize>,
        status: Mutex<Option<u16>>,
        identity: Mutex<String>,
        edit: Mutex<Option<(DbPool, String)>>,
    }
    impl SourceConnector for Fake {
        fn descriptor(&self) -> ProviderDescriptor {
            ProviderDescriptor {
                key: self.provider.into(),
                label: "Fixture".into(),
            }
        }
        fn account(&self, _: &str) -> Result<String, CrawlerError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some((pool, id)) = self.edit.lock().unwrap().take() {
                pool.get()
                    .unwrap()
                    .execute(
                        "UPDATE external_credentials SET version=version+1 WHERE id=?1",
                        [id],
                    )
                    .unwrap();
            }
            Ok(self.identity.lock().unwrap().clone())
        }
        fn following(&self, p: usize, _: &str) -> Result<FeedPage, CrawlerError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(code) = *self.status.lock().unwrap() {
                return Err(CrawlerError::UpstreamStatus(code));
            }
            Ok(if p == 1 {
                page(&["10", "9"], false)
            } else {
                page(&["8", "7"], true)
            })
        }
        fn content(&self, _: &str, _: Option<&str>) -> Result<Content, CrawlerError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            if let Some(code) = *self.status.lock().unwrap() {
                return Err(CrawlerError::UpstreamStatus(code));
            }
            Ok(Content {
                title: "Fixture title".into(),
                author_key: "7".into(),
                author_name: Some("Test author".into()),
                published_at: Some(100),
                tags: vec![],
                media: vec!["https://i.pximg.net/fixture.png".into()],
            })
        }
        fn download(&self, _: &str, _: Option<&str>) -> Result<HttpResponse, CrawlerError> {
            self.calls.fetch_add(1, Ordering::SeqCst);
            let mut bytes = std::io::Cursor::new(Vec::new());
            image::DynamicImage::new_rgb8(1, 1)
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            Ok(HttpResponse {
                status: 200,
                content_type: Some("image/png".into()),
                body: bytes.into_inner(),
            })
        }
    }
    fn setup() -> (TestDatabase, CrawlerService, Arc<Fake>, String) {
        setup_with_provider("pixiv")
    }

    fn setup_with_provider(
        provider: &'static str,
    ) -> (TestDatabase, CrawlerService, Arc<Fake>, String) {
        let db = TestDatabase::new();
        let config = db.config();
        let credentials =
            ExternalCredentialService::new(db.pool.clone(), config.pixiv_encryption_key()).unwrap();
        let c = credentials
            .create(
                1,
                CreateCredential {
                    provider: "pixiv".into(),
                    display_name: "Fixture".into(),
                    secret: "test-only".into(),
                    make_default: false,
                },
            )
            .unwrap();
        let fake = Arc::new(Fake {
            provider,
            calls: Arc::new(AtomicUsize::new(0)),
            status: Mutex::new(None),
            identity: Mutex::new("123".into()),
            edit: Mutex::new(None),
        });
        let mut registry = ConnectorRegistry::default();
        registry.register(fake.clone());
        let jobs = JobService::new(db.pool.clone());
        let svc = CrawlerService::new(
            db.pool.clone(),
            credentials,
            registry,
            IntakeService::new(db.pool.clone()),
            ItemService::new(db.pool.clone(), config.clone()),
            jobs,
            config,
        );
        svc.ensure_job().unwrap();
        (db, svc, fake, c.id)
    }
    fn context(svc: &CrawlerService) -> JobContext {
        let mut c = JobContext::new(
            CRAWLER_JOB.into(),
            json!({"v":1}),
            svc.jobs.get(CRAWLER_JOB).unwrap().unwrap().checkpoint,
            10,
        );
        c.lease_id = Some("worker".into());
        svc.db
            .get()
            .unwrap()
            .execute(
                "UPDATE jobs SET status='running',worker_id='worker' WHERE id=?1",
                [CRAWLER_JOB],
            )
            .unwrap();
        c
    }
    fn discover_only(svc: &CrawlerService) {
        let context = context(svc);
        svc.discover(
            &context,
            "worker",
            &mut Checkpoint::default(),
            &mut BTreeMap::new(),
            &crate::common::env::CrawlerConfig::default(),
        )
        .unwrap();
    }

    #[test]
    fn anonymous_x_link_passes_the_worker_guards_and_reaches_review() {
        let (db, svc, fake, _) = setup_with_provider("x");
        db.pool
            .get()
            .unwrap()
            .execute("DELETE FROM external_credentials", [])
            .unwrap();
        let intake = svc
            .intakes
            .enqueue_manual(1, "twitter.com/example/status/42/photo/1", "")
            .unwrap();
        assert_eq!(intake.provider, "x");
        assert_eq!(intake.source_url, "https://x.com/i/web/status/42");
        assert_eq!(intake.blocked_reason, None);

        svc.execute(&context(&svc)).unwrap();

        let staged = svc.intakes.get(1, intake.id).unwrap();
        assert_eq!(staged.status, "staged");
        assert_eq!(staged.media_count, Some(1));
        assert!(staged.metadata.get("credential_id").is_none());
        assert_eq!(fake.calls.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn bilibili_backoff_does_not_hide_other_providers_behind_a_full_window() {
        let (_db, svc, _, _) = setup_with_provider("x");
        let links: Vec<_> = (1..=100)
            .map(|id| format!("https://t.bilibili.com/{id}"))
            .collect();
        svc.intakes.enqueue_manual_batch(1, &links, "").unwrap();
        let x = svc
            .intakes
            .enqueue_manual(1, "https://x.com/example/status/42", "")
            .unwrap();
        let mut context = context(&svc);
        context.checkpoint = json!({
            "v": 2,
            "provider_backoff": {
                "bilibili": {"retry_at": Utc::now().timestamp() + 600, "error_code": "http_429"}
            }
        });

        svc.execute(&context).unwrap();

        assert_eq!(svc.intakes.get(1, x.id).unwrap().status, "staged");
        let due = svc.intakes.due_records(0, &[]).unwrap();
        assert_eq!(due.len(), 100);
        assert!(
            due.iter()
                .all(|row| row.provider == "bilibili" && row.status == "queued")
        );
    }

    #[test]
    fn old_account_backlog_does_not_starve_new_account_downloads() {
        for verify_required in [false, true] {
            let (_db, svc, fake, credential_id) = setup();
            let conn = svc.db.get().unwrap();
            let state = if verify_required {
                json!({"v": 1, "verify_required": true})
            } else {
                json!({"v": 1, "account_key": "123", "verify_required": false})
            };
            conn.execute(
                "UPDATE external_credentials SET sync_state_json=?1 WHERE id=?2",
                params![state.to_string(), credential_id],
            )
            .unwrap();
            let now = Utc::now().timestamp();
            for n in 0..120 {
                conn.execute(
                    "INSERT INTO intakes(owner_user_id,provider,source_key,source_url,metadata_json,status,created_at,updated_at) VALUES(1,'pixiv',?1,?2,?3,'queued',?4,?4)",
                    params![format!("old-{n}"), format!("https://www.pixiv.net/artworks/{}", 1000+n), json!({"credential_id":credential_id,"credential_account_key":"old-account"}).to_string(), now],
                ).unwrap();
            }
            conn.execute(
                "INSERT INTO intakes(owner_user_id,provider,source_key,source_url,metadata_json,status,created_at,updated_at) VALUES(1,'pixiv','new','https://www.pixiv.net/artworks/9999',?1,'queued',?2,?2)",
                params![json!({"credential_id":credential_id,"credential_account_key":"123"}).to_string(), now],
            ).unwrap();
            drop(conn);

            let mut checkpoint = Checkpoint::default();
            svc.download(
                &context(&svc),
                "worker",
                &mut checkpoint,
                &mut BTreeMap::new(),
                &crate::common::env::CrawlerConfig::default(),
            )
            .unwrap();

            let conn = svc.db.get().unwrap();
            let status: String = conn
                .query_row(
                    "SELECT status FROM intakes WHERE source_key='new'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            assert_eq!(status, "staged", "verify_required={verify_required}");
            let unchanged: i64 = conn
                .query_row("SELECT COUNT(*) FROM intakes WHERE source_key LIKE 'old-%' AND status='queued' AND attempt_count=0", [], |r| r.get(0))
                .unwrap();
            assert_eq!(unchanged, 120);
            assert_eq!(checkpoint.last_processed, 1);
            assert!(fake.calls.load(Ordering::SeqCst) >= 2);
        }
    }
    #[test]
    fn manual_link_verifies_and_binds_identity_before_download() {
        let (_db, svc, _, credential_id) = setup();
        let item = svc
            .intakes
            .enqueue_manual(
                1,
                "https://www.pixiv.net/en/artworks/12345?foo=1",
                &credential_id,
            )
            .unwrap();
        assert_eq!(item.status, "queued");
        assert!(item.metadata["credential_account_key"].is_null());
        svc.download(
            &context(&svc),
            "worker",
            &mut Checkpoint::default(),
            &mut BTreeMap::new(),
            &crate::common::env::CrawlerConfig::default(),
        )
        .unwrap();
        let completed = svc.intakes.get(1, item.id).unwrap();
        assert_eq!(completed.status, "staged");
        assert_eq!(completed.author_name.as_deref(), Some("Test author"));
        assert_eq!(completed.metadata["author_key"], "7");
        assert_eq!(completed.metadata["credential_account_key"], "123");
    }
    #[test]
    fn single_job_survives_restarts_and_disabled_legacy_credentials_do_not_fetch() {
        let (_db, svc, fake, id) = setup();
        svc.ensure_job().unwrap();
        svc.ensure_job().unwrap();
        svc.execute(&context(&svc)).unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), 0);
        assert!(!svc.status(1, &id).unwrap().enabled);
        assert_eq!(
            svc.jobs
                .list_page(None, Some("crawler"), None, 1, 10)
                .unwrap()
                .total,
            1
        );
    }
    #[test]
    fn discovery_download_and_legacy_timer_upgrade_finish_in_one_run() {
        let (_db, svc, fake, id) = setup();
        svc.configure(
            1,
            &id,
            SyncInput {
                expected_version: 0,
                enabled: true,
                initial_limit: 2,
            },
        )
        .unwrap();
        // Old download timing and alternating ordering must never defer a new link.
        svc.db
            .get()
            .unwrap()
            .execute(
                "UPDATE jobs SET checkpoint=?1 WHERE id=?2",
                params![json!({
            "v":1,"next_discovery_batch_at":0,"next_download_at":Utc::now().timestamp()+86400,
            "first_phase":true,"discovered_total":7,"processed_total":4
        }).to_string(), CRAWLER_JOB],
            )
            .unwrap();
        let next = svc.execute(&context(&svc)).unwrap();
        let rows = svc
            .intakes
            .list_page(1, 1, 20, Some("staged"), None, None)
            .unwrap();
        assert_eq!(rows.total, 2);
        assert_eq!(rows.items[0].metadata["title"], "Fixture title");
        assert_eq!(rows.items[0].author_name.as_deref(), Some("Test author"));
        assert_eq!(rows.items[0].metadata["credential_id"], id);
        let cp = svc.jobs.get(CRAWLER_JOB).unwrap().unwrap().checkpoint;
        assert_eq!(cp["v"], 2);
        assert_eq!(cp["next_run_at"], next);
        assert!(next >= Utc::now().timestamp() + 3599);
        assert!(cp.get("next_download_at").is_none());
        assert!(cp.get("next_discovery_batch_at").is_none());
        assert!(cp.get("first_phase").is_none());
        assert_eq!(cp["discovered_total"], 9);
        assert_eq!(cp["processed_total"], 6);
        let count = fake.calls.load(Ordering::SeqCst);
        svc.execute(&context(&svc)).unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), count);
    }
    #[test]
    fn legacy_checkpoint_keeps_protection_and_rotation_but_discards_independent_clocks() {
        let cp = normalize_checkpoint(serde_json::from_value(json!({
            "v":1,"next_discovery_batch_at":123,"next_download_at":999,"first_phase":true,
            "last_scan_credential_id":"account-b","last_download_owner_id":2,
            "provider_backoff":{"pixiv":{"retry_at":999,"error_code":"http_429"}},"request_revision":3
        })).unwrap()).unwrap();
        let value = serde_json::to_value(cp).unwrap();
        assert_eq!(value["v"], 2);
        assert_eq!(value["next_run_at"], 123);
        assert_eq!(value["last_scan_credential_id"], "account-b");
        assert_eq!(value["last_download_owner_id"], 2);
        assert_eq!(value["provider_backoff"]["pixiv"]["retry_at"], 999);
        assert_eq!(value["request_revision"], 3);
        assert!(value.get("next_download_at").is_none());
    }
    #[test]
    fn resetting_baseline_requires_confirmation_and_keeps_candidates_and_backfill_configuration() {
        let (_db, svc, fake, id) = setup();
        svc.configure(
            1,
            &id,
            SyncInput {
                expected_version: 0,
                enabled: true,
                initial_limit: 2,
            },
        )
        .unwrap();
        svc.execute(&context(&svc)).unwrap();
        let current = svc.status(1, &id).unwrap();
        assert_eq!(current.last_scanned_id.as_deref(), Some("10"));
        assert_eq!(
            svc.intakes
                .list_page(1, 1, 20, None, None, None)
                .unwrap()
                .total,
            2
        );
        let calls = fake.calls.load(Ordering::SeqCst);
        let action = |version, confirm| SyncAction {
            expected_version: version,
            confirm,
        };
        assert!(matches!(
            svc.action(2, &id, action(current.version, true), true),
            Err(KError::NotFound(_))
        ));
        assert!(matches!(
            svc.action(1, &id, action(current.version, false), true),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            svc.action(1, &id, action(current.version - 1, true), true),
            Err(KError::Conflict(_))
        ));
        let reset = svc
            .action(1, &id, action(current.version, true), true)
            .unwrap();
        assert!(reset.last_scanned_id.is_none());
        assert!(!reset.state.initial_complete);
        assert!(reset.state.pending_head.is_empty() && reset.state.initial_seen.is_empty());
        assert_eq!(reset.config.initial_limit, 2);
        assert!(reset.enabled);
        assert_eq!(fake.calls.load(Ordering::SeqCst), calls);
        assert_eq!(
            svc.intakes
                .list_page(1, 1, 20, None, None, None)
                .unwrap()
                .total,
            2
        );
        let saved = svc
            .configure(
                1,
                &id,
                SyncInput {
                    expected_version: reset.version,
                    enabled: true,
                    initial_limit: 3,
                },
            )
            .unwrap();
        svc.action(1, &id, action(saved.version, false), false)
            .unwrap();
        svc.execute(&context(&svc)).unwrap();
        assert_eq!(
            svc.intakes
                .list_page(1, 1, 20, None, None, None)
                .unwrap()
                .total,
            3
        );
    }
    #[test]
    fn settings_cannot_write_a_last_scanned_id() {
        assert!(
            serde_json::from_value::<SyncInput>(json!({
                "expected_version":0,"enabled":true,"initial_limit":0,"last_scanned_id":"9"
            }))
            .is_err()
        );
    }
    #[test]
    fn a_manual_request_advances_the_whole_pipeline_and_respects_pause_and_backoff() {
        let (_db, svc, _fake, id) = setup();
        svc.configure(
            1,
            &id,
            SyncInput {
                expected_version: 0,
                enabled: true,
                initial_limit: 0,
            },
        )
        .unwrap();
        svc.action(
            1,
            &id,
            SyncAction {
                expected_version: 1,
                confirm: false,
            },
            false,
        )
        .unwrap();
        let cp = svc.jobs.get(CRAWLER_JOB).unwrap().unwrap().checkpoint;
        assert!(cp["next_run_at"].as_i64().unwrap() <= Utc::now().timestamp());
        assert!(svc.status(2, &id).is_err());
        assert!(
            svc.action(
                1,
                &id,
                SyncAction {
                    expected_version: 1,
                    confirm: false
                },
                false
            )
            .is_err()
        );
        svc.db
            .get()
            .unwrap()
            .execute("UPDATE jobs SET paused=1 WHERE id=?1", [CRAWLER_JOB])
            .unwrap();
        assert!(
            svc.action(
                1,
                &id,
                SyncAction {
                    expected_version: 2,
                    confirm: false
                },
                false
            )
            .is_err()
        );
    }
    #[test]
    fn stale_discovery_cannot_insert_links_or_commit_a_cursor() {
        let (db, svc, fake, id) = setup();
        svc.configure(
            1,
            &id,
            SyncInput {
                expected_version: 0,
                enabled: true,
                initial_limit: 2,
            },
        )
        .unwrap();
        *fake.edit.lock().unwrap() = Some((db.pool.clone(), id.clone()));
        svc.execute(&context(&svc)).unwrap();
        assert_eq!(
            svc.intakes
                .list_page(1, 1, 20, None, None, None)
                .unwrap()
                .total,
            0
        );
        assert!(!svc.status(1, &id).unwrap().state.initial_complete);
    }
    #[test]
    fn account_change_blocks_without_enumerating_feed_or_overwriting_old_boundary() {
        let (_db, svc, fake, id) = setup();
        svc.configure(
            1,
            &id,
            SyncInput {
                expected_version: 0,
                enabled: true,
                initial_limit: 0,
            },
        )
        .unwrap();
        svc.execute(&context(&svc)).unwrap();
        let old = svc.status(1, &id).unwrap();
        *fake.identity.lock().unwrap() = "456".into();
        svc.db
            .get()
            .unwrap()
            .execute(
                "UPDATE external_credentials SET next_sync_at=0 WHERE id=?1",
                [&id],
            )
            .unwrap();
        let count = fake.calls.load(Ordering::SeqCst);
        svc.execute(&context(&svc)).unwrap();
        let new = svc.status(1, &id).unwrap();
        assert_eq!(new.state.blocked.as_deref(), Some("account_changed"));
        assert_eq!(new.state.anchors, old.state.anchors);
        assert_eq!(fake.calls.load(Ordering::SeqCst), count + 1);
        assert!(new.next_sync_at.is_none());
    }
    #[test]
    fn platform_403_defers_both_stages_without_spending_later_link_attempts() {
        let (_db, svc, fake, id) = setup();
        svc.configure(
            1,
            &id,
            SyncInput {
                expected_version: 0,
                enabled: true,
                initial_limit: 2,
            },
        )
        .unwrap();
        discover_only(&svc);
        *fake.status.lock().unwrap() = Some(403);
        svc.execute(&context(&svc)).unwrap();
        let rows = svc.intakes.list_page(1, 1, 20, None, None, None).unwrap();
        assert_eq!(rows.items.iter().map(|r| r.attempt_count).sum::<i32>(), 1);
        assert_eq!(
            rows.items.iter().filter(|r| r.status == "queued").count(),
            1
        );
        let cp = svc.jobs.get(CRAWLER_JOB).unwrap().unwrap().checkpoint;
        assert!(
            cp["provider_backoff"]["pixiv"]["retry_at"]
                .as_i64()
                .unwrap()
                > Utc::now().timestamp()
        );
    }
    #[test]
    fn edited_cookie_is_reverified_before_any_download_and_cannot_change_accounts_silently() {
        use crate::service::external_credential_service::UpdateCredential;
        let (_db, svc, fake, id) = setup();
        svc.configure(
            1,
            &id,
            SyncInput {
                expected_version: 0,
                enabled: true,
                initial_limit: 2,
            },
        )
        .unwrap();
        discover_only(&svc);
        let version = svc.status(1, &id).unwrap().version;
        svc.credentials
            .update(
                1,
                &id,
                UpdateCredential {
                    expected_version: version,
                    display_name: None,
                    secret: Some("test-replacement".into()),
                    remove_fields: vec![],
                },
            )
            .unwrap();
        *fake.identity.lock().unwrap() = "456".into();
        let count = fake.calls.load(Ordering::SeqCst);
        svc.execute(&context(&svc)).unwrap();
        assert_eq!(fake.calls.load(Ordering::SeqCst), count + 1);
        assert_eq!(
            svc.status(1, &id).unwrap().state.blocked.as_deref(),
            Some("account_changed")
        );
        let rows = svc.intakes.list_page(1, 1, 20, None, None, None).unwrap();
        assert!(
            rows.items
                .iter()
                .all(|r| r.attempt_count == 0 && r.status == "queued")
        );
        let version = svc.status(1, &id).unwrap().version;
        svc.action(
            1,
            &id,
            SyncAction {
                expected_version: version,
                confirm: true,
            },
            true,
        )
        .unwrap();
        svc.execute(&context(&svc)).unwrap();
        let rows = svc.intakes.list_page(1, 1, 20, None, None, None).unwrap();
        assert!(
            rows.items.iter().all(|r| r.attempt_count == 0
                && r.status == "queued"
                && r.blocked_reason.is_some())
        );
    }
}
