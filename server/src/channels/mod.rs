mod delivery;
mod distribution;
mod hooks;
mod media;
mod pacing;
pub mod telegram;
mod telegram_admin;
mod telegram_delivery;
mod telegram_receiver;
#[cfg(test)]
mod tests;
use crate::{
    common::{
        credential_cipher::CredentialCipher,
        env::AppConfig,
        file_type::{FileKind, FileType},
        response::KError,
    },
    db::DbPool,
    events::{
        EventContext, EventKind, EventOptions, EventPayload, EventPublisher, EventSystem,
        HookResult, now_ms,
    },
};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};
use telegram::{ApiError, Telegram};
use uuid::Uuid;
fn err(e: impl std::fmt::Display) -> KError {
    KError::InternalServerError(format!("Channel database: {e}"))
}
fn bad(s: &str) -> KError {
    KError::BadRequest(s.into())
}
fn api_error(e: ApiError) -> KError {
    KError::BadGateway(e.code.into())
}
fn valid_name(s: &str) -> Result<(), KError> {
    if s.trim().is_empty() || s.chars().count() > 100 {
        Err(bad("名称需要1–100字符"))
    } else {
        Ok(())
    }
}
fn identifier(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 24
        && s.bytes().all(|b| b.is_ascii_digit())
        && s.parse::<i64>().is_ok_and(|v| v > 0)
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct ChannelConfig {
    pub admin_user_ids: Vec<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ChannelState {
    pub username: String,
    pub health: String,
    pub error: Option<String>,
    pub offset: i64,
    pub receiver_owner: Option<String>,
    pub receiver_until: i64,
    pub generation: i64,
    pub cooldown_until: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Channel {
    pub id: i64,
    pub provider: String,
    pub external_bot_id: String,
    pub name: String,
    pub owner_user_id: i32,
    pub enabled: bool,
    pub config: ChannelConfig,
    pub state: ChannelState,
    pub version: i64,
    pub credentials_configured: bool,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChannelForm {
    pub name: String,
    pub token: Option<String>,
    pub enabled: bool,
    #[serde(default)]
    pub admin_user_ids: Vec<String>,
    pub expected_version: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct RoomState {
    pub verified: bool,
    pub health: String,
    pub error: Option<String>,
    pub cooldown_until: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Room {
    pub id: i64,
    pub channel_id: i64,
    pub kind: String,
    pub external_id: String,
    pub sub_id: String,
    pub name: String,
    pub enabled: bool,
    pub state: RoomState,
    pub version: i64,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RoomForm {
    pub channel_id: i64,
    pub kind: String,
    pub external_id: String,
    #[serde(default)]
    pub sub_id: String,
    pub name: String,
    pub enabled: bool,
    pub expected_version: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default, deny_unknown_fields)]
pub struct Condition {
    pub steps: Vec<TagCondition>,
    pub allow_all: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TagCondition {
    #[serde(default)]
    pub thumbnail_ready: bool,
    #[serde(default)]
    pub tag_ids: Vec<i64>,
    #[serde(default)]
    pub include_descendants: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushSubscription {
    pub id: i64,
    pub room_id: i64,
    pub name: String,
    pub creator_id: i32,
    pub enabled: bool,
    pub triggers: Vec<String>,
    pub condition: Condition,
    pub template: String,
    pub media_mode: String,
    pub version: i64,
    pub revision: i64,
    pub invalid_reason: Option<String>,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SubscriptionForm {
    pub room_id: i64,
    pub name: String,
    pub enabled: bool,
    pub triggers: Vec<String>,
    pub condition: Condition,
    pub template: String,
    pub media_mode: String,
    pub expected_version: Option<i64>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SendRequest {
    pub channel_id: i64,
    pub room_id: Option<i64>,
    pub subscription_id: Option<i64>,
    pub revision: Option<i64>,
    pub item_id: Option<i64>,
    pub item_hash: Option<String>,
    pub chat_id: String,
    pub thread_id: String,
    pub text: String,
    pub media_mode: String,
    pub purpose: String,
    pub sender_user_id: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Command {
    pub channel_id: i64,
    pub update_id: String,
    pub sender_user_id: Option<String>,
    pub sender_name: String,
    pub chat_id: String,
    pub thread_id: String,
    pub chat_kind: String,
    pub text: String,
    pub directed: bool,
    pub received_at: i64,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Notice {
    pub channel_id: i64,
    pub update_id: String,
    pub chat_id: String,
    pub migrated_to: Option<String>,
    pub removed: bool,
}
#[derive(Deserialize, Default)]
pub struct Query {
    pub page: Option<u32>,
    pub page_size: Option<u32>,
    pub channel_id: Option<i64>,
    pub room_id: Option<i64>,
    pub subscription_id: Option<i64>,
    pub status: Option<String>,
}
#[derive(Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub page: u32,
    pub page_size: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub queued_sends: Option<i64>,
}
fn page(q: &Query) -> (u32, u32, i64) {
    let p = q.page.unwrap_or(1).clamp(1, 1000000);
    let n = q.page_size.unwrap_or(20).clamp(1, 100);
    (p, n, (p - 1) as i64 * n as i64)
}
pub struct Core {
    pub db: DbPool,
    pub config: Arc<AppConfig>,
    pub telegram_api: Arc<dyn Telegram>,
    adapters: delivery::AdapterRegistry,
    cipher: Option<CredentialCipher>,
    sending: Mutex<HashSet<i64>>,
}
#[derive(Clone)]
pub struct ChannelService {
    pub core: Arc<Core>,
    pub events: EventPublisher,
}
impl ChannelService {
    pub fn new(db: DbPool, config: Arc<AppConfig>, api: Arc<dyn Telegram>) -> Self {
        let cipher = config
            .channel_encryption_key()
            .and_then(|key| CredentialCipher::new(key).ok());
        Self {
            core: Arc::new(Core {
                db,
                config,
                adapters: delivery::AdapterRegistry::new([Arc::new(
                    telegram_delivery::TelegramDelivery::new(api.clone()),
                )
                    as Arc<dyn delivery::DeliveryAdapter>])
                .expect("unique built-in adapters"),
                telegram_api: api,
                cipher,
                sending: Mutex::new(HashSet::new()),
            }),
            events: EventPublisher::default(),
        }
    }
    pub fn with_events(mut self, events: EventPublisher) -> Self {
        self.events = events;
        self
    }
    pub fn register(&self, system: &mut EventSystem) -> Result<(), &'static str> {
        for (name, kind) in [
            ("channel_distribution_tags", EventKind::ItemTagsChanged),
            ("channel_distribution_imports", EventKind::ItemsImported),
            (
                "channel_distribution_thumbnails",
                EventKind::ThumbnailGenerated,
            ),
        ] {
            let core = self.core.clone();
            system.register_context(name, kind, move |e, c| {
                let s = Self {
                    core: core.clone(),
                    events: c.publisher.clone(),
                };
                s.plan(e, c)
                    .unwrap_or_else(|_| HookResult::Retryable("planning_failed"))
            })?;
        }
        let core = self.core.clone();
        system.register_async(
            "channel_send",
            EventKind::ChannelSendRequested,
            move |e, c| {
                let s = Self {
                    core: core.clone(),
                    events: c.publisher.clone(),
                };
                Box::pin(async move {
                    s.send(&e, &c)
                        .await
                        .unwrap_or_else(|_| HookResult::Suspend("storage_error"))
                })
            },
        )?;
        let core = self.core.clone();
        system.register_context(
            "channel_command",
            EventKind::ChannelCommandReceived,
            move |e, c| {
                let s = Self {
                    core: core.clone(),
                    events: c.publisher.clone(),
                };
                s.command(&e, c)
                    .unwrap_or_else(|_| HookResult::Retryable("command_failed"))
            },
        )?;
        let core = self.core.clone();
        system.register_context(
            "channel_notice",
            EventKind::ChannelPlatformNoticeReceived,
            move |e, c| {
                let s = Self {
                    core: core.clone(),
                    events: c.publisher.clone(),
                };
                s.notice(&e, c)
                    .unwrap_or_else(|_| HookResult::Retryable("notice_failed"))
            },
        )?;
        Ok(())
    }
    pub fn channel(&self, id: i64) -> Result<Channel, KError> {
        let c = self.core.db.get().map_err(err)?;
        Self::channel_tx(&c, id)
    }
    fn channel_tx(c: &Connection, id: i64) -> Result<Channel, KError> {
        c.query_row(
            "SELECT id,provider,external_bot_id,name,owner_user_id,enabled,config_json,state_json,version,length(encrypted_credentials)>0 FROM message_channels WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| {
                Ok(Channel {
                    id: r.get(0)?,
                    provider: r.get(1)?,
                    external_bot_id: r.get(2)?,
                    name: r.get(3)?,
                    owner_user_id: r.get(4)?,
                    enabled: r.get(5)?,
                    config: from_json(r.get(6)?)?,
                    state: from_json(r.get(7)?)?,
                    version: r.get(8)?,
                    credentials_configured: r.get(9)?,
                })
            },
        ).optional().map_err(err)?.ok_or_else(|| KError::NotFound("Channel not found".into()))
    }
    pub fn room(&self, id: i64) -> Result<Room, KError> {
        let c = self.core.db.get().map_err(err)?;
        Self::room_tx(&c, id)
    }
    fn room_tx(c: &Connection, id: i64) -> Result<Room, KError> {
        c.query_row(
            "SELECT id,channel_id,kind,external_id,sub_id,name,enabled,state_json,version FROM channel_rooms WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| {
                Ok(Room {
                    id: r.get(0)?,
                    channel_id: r.get(1)?,
                    kind: r.get(2)?,
                    external_id: r.get(3)?,
                    sub_id: r.get(4)?,
                    name: r.get(5)?,
                    enabled: r.get(6)?,
                    state: from_json(r.get(7)?)?,
                    version: r.get(8)?,
                })
            },
        ).optional().map_err(err)?.ok_or_else(|| KError::NotFound("Room not found".into()))
    }
    pub fn subscription(&self, id: i64) -> Result<PushSubscription, KError> {
        let c = self.core.db.get().map_err(err)?;
        let mut sub = Self::subscription_tx(&c, id)?;
        sub.invalid_reason = validate_tags(&c, &sub.condition)
            .err()
            .map(|_| "筛选条件无效，请重新编辑订阅".into());
        Ok(sub)
    }
    fn subscription_tx(c: &Connection, id: i64) -> Result<PushSubscription, KError> {
        c.query_row(
            "SELECT id,room_id,name,creator_id,enabled,triggers_json,condition_json,template,media_mode,version,revision FROM channel_subscriptions WHERE id=?1 AND deleted_at IS NULL",
            [id],
            |r| {
                Ok(PushSubscription {
                    id: r.get(0)?,
                    room_id: r.get(1)?,
                    name: r.get(2)?,
                    creator_id: r.get(3)?,
                    enabled: r.get(4)?,
                    triggers: from_json(r.get(5)?)?,
                    condition: serde_json::from_str::<Condition>(&r.get::<_, String>(6)?).unwrap_or_else(|_| Condition { steps: vec![TagCondition { tag_ids: vec![], include_descendants: false, thumbnail_ready: false }], allow_all: false }),
                    template: r.get(7)?,
                    media_mode: r.get(8)?,
                    version: r.get(9)?,
                    revision: r.get(10)?,
                    invalid_reason: None,
                })
            },
        ).optional().map_err(err)?.ok_or_else(|| KError::NotFound("Push subscription not found".into()))
    }
    pub fn list_channels(&self, q: &Query) -> Result<Page<Channel>, KError> {
        self.list_ids(q, "message_channels", "deleted_at IS NULL", vec![], |id| {
            self.channel(id)
        })
    }
    pub fn list_rooms(&self, q: &Query) -> Result<Page<Room>, KError> {
        self.list_ids(
            q,
            "channel_rooms",
            "deleted_at IS NULL AND (?1 IS NULL OR channel_id=?1)",
            vec![q.channel_id],
            |id| self.room(id),
        )
    }
    pub fn list_subscriptions(&self, q: &Query) -> Result<Page<PushSubscription>, KError> {
        self.list_ids(q,"channel_subscriptions","deleted_at IS NULL AND (?1 IS NULL OR room_id=?1) AND (?2 IS NULL OR room_id IN (SELECT id FROM channel_rooms WHERE channel_id=?2))",vec![q.room_id,q.channel_id],|id|self.subscription(id))
    }
    fn list_ids<T>(
        &self,
        q: &Query,
        table: &str,
        filter: &str,
        values: Vec<Option<i64>>,
        get: impl Fn(i64) -> Result<T, KError>,
    ) -> Result<Page<T>, KError> {
        let (p, n, offset) = page(q);
        let ids;
        let total;
        {
            let c = self.core.db.get().map_err(err)?;
            total = c
                .query_row(
                    &format!("SELECT COUNT(*) FROM {table} WHERE {filter}"),
                    rusqlite::params_from_iter(values.iter()),
                    |r| r.get(0),
                )
                .map_err(err)?;
            let mut stmt=c.prepare(&format!("SELECT id FROM {table} WHERE {filter} ORDER BY id DESC LIMIT {n} OFFSET {offset}")).map_err(err)?;
            ids = stmt
                .query_map(rusqlite::params_from_iter(values.iter()), |r| {
                    r.get::<_, i64>(0)
                })
                .map_err(err)?
                .collect::<Result<Vec<_>, _>>()
                .map_err(err)?;
        }
        let items = ids.into_iter().map(get).collect::<Result<_, _>>()?;
        Ok(Page {
            items,
            total,
            page: p,
            page_size: n,
            queued_sends: None,
        })
    }
    pub fn save_subscription(
        &self,
        id: Option<i64>,
        actor: i32,
        mut f: SubscriptionForm,
    ) -> Result<PushSubscription, KError> {
        if f.triggers
            .iter()
            .any(|trigger| trigger == "items_imported_created")
        {
            f.media_mode = "original".into();
        }
        valid_name(&f.name)?;
        validate_template(&f.template)?;
        if !["preview", "original"].contains(&f.media_mode.as_str())
            || f.triggers.is_empty()
            || f.triggers.len() > 5
            || f.triggers.iter().any(|t| {
                ![
                    "item_tags_changed",
                    "items_imported_created",
                    "items_imported_reused",
                    "items_imported_restored",
                    "thumbnail_generated",
                ]
                .contains(&t.as_str())
            })
        {
            return Err(bad("触发类型或发送方式无效"));
        }
        validate_condition(&f.condition)?;
        let new_id;
        {
            let mut c = self.core.db.get().map_err(err)?;
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(err)?;
            let room = Self::room_tx(&tx, f.room_id)?;
            Self::channel_tx(&tx, room.channel_id)?;
            validate_tags(&tx, &f.condition)?;
            let room_count:i64=tx.query_row("SELECT COUNT(*) FROM channel_subscriptions WHERE room_id=?1 AND deleted_at IS NULL AND id!=?2",params![f.room_id,id.unwrap_or(0)],|r|r.get(0)).map_err(err)?;
            let global:i64=tx.query_row("SELECT COUNT(*) FROM channel_subscriptions WHERE enabled=1 AND deleted_at IS NULL AND id!=?1",[id.unwrap_or(0)],|r|r.get(0)).map_err(err)?;
            if room_count >= 20 || (f.enabled && global >= 200) {
                return Err(bad("单频道最多20条订阅，全局最多200条启用订阅"));
            }
            if let Some(id) = id {
                let old = Self::subscription_tx(&tx, id)?;
                if Some(old.version) != f.expected_version {
                    return Err(KError::Conflict("Subscription changed".into()));
                }
                let changed = old.room_id != f.room_id
                    || old.enabled != f.enabled
                    || old.triggers != f.triggers
                    || serde_json::to_value(&old.condition)? != serde_json::to_value(&f.condition)?
                    || old.template != f.template
                    || old.media_mode != f.media_mode;
                tx.execute("UPDATE channel_subscriptions SET room_id=?1,name=?2,enabled=?3,triggers_json=?4,condition_json=?5,template=?6,media_mode=?7,version=version+1,revision=revision+?8,updated_at=?9 WHERE id=?10",params![f.room_id,f.name.trim(),f.enabled,serde_json::to_string(&f.triggers)?,serde_json::to_string(&f.condition)?,f.template,f.media_mode,changed as i64,now_ms(),id]).map_err(err)?;

                new_id = id;
            } else {
                tx.execute("INSERT INTO channel_subscriptions (room_id,name,creator_id,enabled,triggers_json,condition_json,template,media_mode,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?8,?9,?9)",params![f.room_id,f.name.trim(),actor,f.enabled,serde_json::to_string(&f.triggers)?,serde_json::to_string(&f.condition)?,f.template,f.media_mode,now_ms()]).map_err(err)?;

                new_id = tx.last_insert_rowid();
            }
            tx.commit().map_err(err)?;
        }
        self.subscription(new_id)
    }
    pub fn delete(&self, kind: &str, id: i64, version: i64) -> Result<(), KError> {
        let table = match kind {
            "connections" => "message_channels",
            "rooms" => "channel_rooms",
            "subscriptions" => "channel_subscriptions",
            _ => return Err(bad("Unknown channel entity")),
        };
        let mut c = self.core.db.get().map_err(err)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let n=tx.execute(&format!("UPDATE {table} SET deleted_at=?1,enabled=0,version=version+1,updated_at=?1 WHERE id=?2 AND version=?3 AND deleted_at IS NULL"),params![now_ms(),id,version]).map_err(err)?;
        if n != 1 {
            return Err(KError::Conflict("Configuration changed".into()));
        }
        if kind == "connections" {
            tx.execute("UPDATE channel_subscriptions SET enabled=0,revision=revision+1,version=version+1,updated_at=?1 WHERE room_id IN (SELECT id FROM channel_rooms WHERE channel_id=?2) AND deleted_at IS NULL",params![now_ms(),id]).map_err(err)?;
            tx.execute("UPDATE channel_rooms SET enabled=0,version=version+1,updated_at=?1 WHERE channel_id=?2 AND deleted_at IS NULL",params![now_ms(),id]).map_err(err)?;
        } else if kind == "rooms" {
            tx.execute("UPDATE channel_subscriptions SET enabled=0,revision=revision+1,version=version+1,updated_at=?1 WHERE room_id=?2 AND deleted_at IS NULL",params![now_ms(),id]).map_err(err)?;
        }
        tx.commit().map_err(err)
    }
    fn encrypt(&self, provider: &str, id: i64, token: &str) -> Result<String, KError> {
        self.core
            .cipher
            .as_ref()
            .ok_or_else(|| bad("请配置PICFOLIO_CHANNEL_ENCRYPTION_KEY（至少16字符）"))?
            .encrypt(format!("{provider}:{id}").as_bytes(), token)
    }
    fn token(&self, id: i64) -> Result<String, KError> {
        let c = self.core.db.get().map_err(err)?;
        let (text, provider): (String, String) = c.query_row(
            "SELECT encrypted_credentials,provider FROM message_channels WHERE id=?1 AND deleted_at IS NULL",
            [id], |row| Ok((row.get(0)?, row.get(1)?)),
        ).map_err(err)?;
        drop(c);
        self.core
            .cipher
            .as_ref()
            .ok_or_else(|| bad("渠道加密密钥未配置"))?
            .decrypt(format!("{provider}:{id}").as_bytes(), &text)
    }
    fn update_channel_state(
        &self,
        id: i64,
        f: impl FnOnce(&mut ChannelState),
    ) -> Result<(), KError> {
        let mut c = self.core.db.get().map_err(err)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let mut state = Self::channel_tx(&tx, id)?.state;
        f(&mut state);
        tx.execute(
            "UPDATE message_channels SET state_json=?1 WHERE id=?2",
            params![serde_json::to_string(&state)?, id],
        )
        .map_err(err)?;
        tx.commit().map_err(err)
    }
    fn update_room_state(&self, id: i64, f: impl FnOnce(&mut RoomState)) -> Result<(), KError> {
        let mut c = self.core.db.get().map_err(err)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let mut state = Self::room_tx(&tx, id)?.state;
        f(&mut state);
        tx.execute(
            "UPDATE channel_rooms SET state_json=?1 WHERE id=?2",
            params![serde_json::to_string(&state)?, id],
        )
        .map_err(err)?;
        tx.commit().map_err(err)
    }
}
fn from_json<T: serde::de::DeserializeOwned>(s: String) -> rusqlite::Result<T> {
    serde_json::from_str(&s).map_err(|e| {
        rusqlite::Error::FromSqlConversionFailure(0, rusqlite::types::Type::Text, Box::new(e))
    })
}
fn id_string(v: Option<&Value>) -> Option<String> {
    match v? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}
fn validate_token(t: &str) -> Result<(), KError> {
    if t.len() > 256
        || !t.split_once(':').is_some_and(|(a, b)| {
            identifier(a)
                && b.len() >= 16
                && b.bytes()
                    .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
        })
    {
        Err(bad("Telegram Bot Token格式无效"))
    } else {
        Ok(())
    }
}
fn validate_condition(c: &Condition) -> Result<(), KError> {
    if c.steps.len() > 100
        || c.steps.iter().any(|step| {
            (step.thumbnail_ready && (!step.tag_ids.is_empty() || step.include_descendants))
                || (!step.thumbnail_ready && step.tag_ids.is_empty())
                || step.tag_ids.len() > 100
                || step.tag_ids.iter().any(|id| *id <= 0)
        })
    {
        return Err(bad("标签筛选条件无效"));
    }
    Ok(())
}
fn validate_tags(c: &Connection, condition: &Condition) -> Result<(), KError> {
    validate_condition(condition)?;
    for id in condition.steps.iter().flat_map(|step| &step.tag_ids) {
        let valid: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM tags WHERE id=?1 AND is_delete=0)",
                [id],
                |r| r.get(0),
            )
            .map_err(err)?;
        if !valid {
            return Err(bad("订阅包含已失效标签"));
        }
    }
    Ok(())
}
const VARIABLES: &[&str] = &[
    "name",
    "item_id",
    "tags",
    "source_urls",
    "created_at",
    "detail_url",
];
fn validate_template(s: &str) -> Result<(), KError> {
    if s.len() > 8192 {
        return Err(bad("模板不能超过8KiB"));
    }
    let mut rest = s;
    while let Some(start) = rest.find("{{") {
        let after = &rest[start + 2..];
        let end = after.find("}}").ok_or_else(|| bad("模板变量未闭合"))?;
        if !VARIABLES.contains(&after[..end].trim()) {
            return Err(bad("未知模板变量"));
        }
        rest = &after[end + 2..];
    }
    if rest.contains("}}") {
        return Err(bad("模板变量格式错误"));
    }
    Ok(())
}
