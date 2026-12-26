use super::*;
use super::{
    delivery::{Progress, Target},
    distribution::*,
};
use crate::events::{Consumer, Event};
#[derive(Clone, Default, Serialize, Deserialize)]
struct Cursor {
    after: i64,
    current: i64,
    item_index: usize,
    created: u64,
    checked: u64,
    #[serde(default)]
    render_failed: u64,
}
struct SendPermit {
    core: Arc<Core>,
    id: i64,
}
impl Drop for SendPermit {
    fn drop(&mut self) {
        self.core
            .sending
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.id);
    }
}
impl ChannelService {
    fn media_changed(&self, r: &SendRequest, progress: &Progress) -> Result<bool, KError> {
        let expected: Vec<_> = progress.parts.iter().flat_map(|part| &part.media).collect();
        if expected.is_empty() {
            return Ok(false);
        }
        let c = self.core.db.get().map_err(err)?;
        let actual = match distribution_media(&c, r.item_id.ok_or_else(|| bad("no image"))?) {
            Ok(media) => media,
            Err(KError::BadRequest(_)) => return Ok(true),
            Err(error) => return Err(error),
        };
        Ok(expected.len() != actual.len()
            || expected
                .iter()
                .zip(&actual)
                .any(|(a, b)| a.id != b.id || a.hash != b.hash))
    }
    pub(super) fn plan(&self, e: &Event, ctx: &EventContext) -> Result<HookResult, KError> {
        let items: Vec<(i64, String)> = match &e.payload {
            EventPayload::ItemTagsChanged(v) => v
                .iter()
                .map(|id| (*id, "item_tags_changed".into()))
                .collect(),
            EventPayload::ItemsImported(v) => v
                .iter()
                .map(|i| {
                    (
                        i.item_id,
                        match i.outcome {
                            crate::events::ImportOutcome::Created => "items_imported_created",
                            crate::events::ImportOutcome::Reused => "items_imported_reused",
                            crate::events::ImportOutcome::Restored => "items_imported_restored",
                        }
                        .into(),
                    )
                })
                .collect(),
            EventPayload::ThumbnailGenerated(v) => v
                .iter()
                .map(|id| (*id, "thumbnail_generated".into()))
                .collect(),
            _ => return Ok(HookResult::Skipped("wrong_event")),
        };
        let initial: Cursor = ctx.load()?;
        let mut done = false;
        ctx.plan_transaction(|tx, limit| {
            let mut cursor = initial.clone();
            let mut exhausted = false;
            let mut planned = Vec::new();
            for _ in 0..limit {
                if cursor.current == 0 {
                    let next: Option<i64> = tx.query_row(
                        "SELECT id FROM channel_subscriptions WHERE id>?1 AND enabled=1 AND deleted_at IS NULL ORDER BY id LIMIT 1",
                        [cursor.after], |row| row.get(0),
                    ).optional().map_err(err)?;
                    let Some(id) = next else {
                        exhausted = true;
                        break;
                    };
                    cursor.current = id;
                    cursor.item_index = 0;
                }
                let sub = Self::subscription_tx(tx, cursor.current).ok();
                if cursor.item_index >= items.len() || sub.as_ref().is_none_or(|sub| !sub.enabled) {
                    cursor.after = cursor.current;
                    cursor.current = 0;
                    continue;
                }
                let (id, trigger) = &items[cursor.item_index];
                cursor.item_index += 1;
                cursor.checked += 1;
                let sub = sub.unwrap();
                if !sub.triggers.contains(trigger) || !admin_exists(tx, sub.creator_id)? {
                    continue;
                }
                let room = match Self::room_tx(tx, sub.room_id) {
                    Ok(room) if room.enabled => room,
                    _ => continue,
                };
                let channel = match Self::channel_tx(tx, room.channel_id) {
                    Ok(channel) if channel.enabled => channel,
                    _ => continue,
                };
                if !admin_exists(tx, channel.owner_user_id)? {
                    continue;
                }
                let Some(event_pic) = picture(tx, *id)? else { continue; };
                let target_id = if trigger == "thumbnail_generated" { event_pic.diff_cover_id.unwrap_or(*id) } else { *id };
                if trigger != "thumbnail_generated" && event_pic.diff_cover_id.is_some_and(|cover| cover != *id) { continue; }
                let Some(pic) = picture(tx, target_id)? else { continue; };
                if trigger == "thumbnail_generated" && !thumbnails_ready(tx, target_id, &self.core.config)? { continue; }
                let matched = match matches(tx, target_id, &sub.condition, &self.core.config) {
                    Ok(value) => value,
                    Err(KError::BadRequest(_)) => false,
                    Err(error) => return Err(error),
                };
                if !matched { continue; }
                let text = match render(tx, &pic, &sub.template) {
                    Ok(text) => text,
                    Err(KError::BadRequest(_)) => {
                        cursor.render_failed += 1;
                        continue;
                    }
                    Err(error) => return Err(error),
                };
                let request = SendRequest {
                    channel_id: channel.id,
                    room_id: Some(room.id),
                    subscription_id: Some(sub.id),
                    revision: Some(sub.revision),
                    item_id: Some(target_id),
                    item_hash: Some(pic.hash.clone()),
                    chat_id: room.external_id,
                    thread_id: room.sub_id,
                    text,
                    media_mode: if trigger == "items_imported_created" { "original".into() } else { sub.media_mode },
                    purpose: "distribution".into(),
                    sender_user_id: None,
                };
                let options = EventOptions {
                    trigger_at: Some(now_ms()),
                    parent_event_id: Some(e.id.to_string()),
                    dedupe_key: Some(format!("send:{}:{}:{}", sub.id, room.id, target_id)),
                    expires_at: None,
                    retain: true,
                };
                planned.push((sub.creator_id, request, options));
            }
            Ok((cursor, planned, exhausted))
        }, |tx, (mut cursor, planned, exhausted)| {
            done = exhausted;
            for (creator, request, options) in planned {
                if self.events.enqueue_tx(tx, e.operation_id, creator,
                    EventPayload::ChannelSendRequested(request), options)?.is_some() {
                    cursor.created += 1;
                }
            }
            ctx.save(tx, serde_json::to_value(&cursor)?, json!({
                "created": cursor.created, "checked": cursor.checked,
                "render_failed": cursor.render_failed
            }))?;
            Ok(())
        })?;
        Ok(if done {
            HookResult::Succeeded
        } else {
            HookResult::Continue(now_ms())
        })
    }
    pub(super) fn command(&self, e: &Event, ctx: &EventContext) -> Result<HookResult, KError> {
        let EventPayload::ChannelCommandReceived(command) = &e.payload else {
            return Ok(HookResult::Skipped("wrong_event"));
        };
        let channel = match self.channel(command.channel_id) {
            Ok(c) if c.enabled => c,
            _ => return Ok(HookResult::Skipped("channel_disabled")),
        };
        let allowed = command
            .sender_user_id
            .as_ref()
            .is_some_and(|id| channel.config.admin_user_ids.contains(id));
        if !allowed || !command.directed {
            ctx.transaction(|tx|ctx.save(tx,Value::Null,json!({"reason":"not_authorized","channel_id":channel.id,"sender_user_id":command.sender_user_id,"sender_name":command.sender_name,"chat_id":command.chat_id,"thread_id":command.thread_id})))?;
            return Ok(HookResult::Skipped("not_authorized"));
        }
        if now_ms() - command.received_at > 300000 {
            return Ok(HookResult::Skipped("expired"));
        }
        let name = command
            .text
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .split('@')
            .next()
            .unwrap_or_default();
        let text = match name {
            "/id" => format!(
                "平台：Telegram\n渠道：{}\n类型：{}\n频道ID：{}\n话题ID：{}",
                channel.name,
                command.chat_kind,
                command.chat_id,
                if command.thread_id.is_empty() {
                    "无"
                } else {
                    &command.thread_id
                }
            ),
            "/help" => {
                "/id — 获取当前频道与话题ID\n/help — 查看帮助\n以上命令仅Bot管理员可用。".into()
            }
            _ => return Ok(HookResult::Skipped("unsupported_command")),
        };
        ctx.transaction(|tx| {
            let current = Self::channel_tx(tx, channel.id)?;
            if !current.enabled || !command.sender_user_id.as_ref()
                .is_some_and(|id| current.config.admin_user_ids.contains(id)) {
                return Ok(());
            }
            let request = SendRequest {
                channel_id: channel.id,
                room_id: None,
                subscription_id: None,
                revision: None,
                item_id: None,
                item_hash: None,
                chat_id: command.chat_id.clone(),
                thread_id: command.thread_id.clone(),
                text,
                media_mode: "text".into(),
                purpose: "reply".into(),
                sender_user_id: command.sender_user_id.clone(),
            };
            self.events.enqueue_tx(tx, e.operation_id, e.actor_id,
                EventPayload::ChannelSendRequested(request), EventOptions {
                    trigger_at: Some(now_ms()),
                    parent_event_id: Some(e.id.to_string()),
                    dedupe_key: Some(format!("reply:{}:{}", channel.id, command.update_id)),
                    expires_at: Some(now_ms() + 300000),
                    retain: false,
                })?;
            let room_id = tx.query_row(
                "SELECT id FROM channel_rooms WHERE channel_id=?1 AND external_id=?2 AND sub_id=?3 AND deleted_at IS NULL",
                params![channel.id, command.chat_id, command.thread_id], |row| row.get::<_, i64>(0),
            ).optional().map_err(err)?;
            if let Some(id) = room_id {
                let mut state = Self::room_tx(tx, id)?.state;
                state.verified = true;
                state.health = "verified".into();
                tx.execute("UPDATE channel_rooms SET state_json=?1 WHERE id=?2",
                    params![serde_json::to_string(&state)?, id]).map_err(err)?;
            }
            ctx.save(tx, Value::Null, json!({
                "channel_id": channel.id,
                "sender_user_id": command.sender_user_id,
                "sender_name": command.sender_name,
                "chat_id": command.chat_id,
                "thread_id": command.thread_id,
                "chat_kind": command.chat_kind,
                "authorized": true
            }))
        })?;
        Ok(HookResult::Succeeded)
    }
    pub(super) fn notice(&self, e: &Event, ctx: &EventContext) -> Result<HookResult, KError> {
        let EventPayload::ChannelPlatformNoticeReceived(n) = &e.payload else {
            return Ok(HookResult::Skipped("wrong_event"));
        };
        ctx.transaction(|tx| {
            if let Some(to) = &n.migrated_to {
                let conflict: bool = tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM channel_rooms WHERE channel_id=?1 AND external_id=?2)",
                    params![n.channel_id, to], |row| row.get(0),
                ).map_err(err)?;
                if conflict {
                    tx.execute("UPDATE channel_rooms SET enabled=0,version=version+1 WHERE channel_id=?1 AND external_id IN (?2,?3)",
                        params![n.channel_id, n.chat_id, to]).map_err(err)?;
                } else {
                    tx.execute("UPDATE channel_rooms SET external_id=?1,version=version+1 WHERE channel_id=?2 AND external_id=?3",
                        params![to, n.channel_id, n.chat_id]).map_err(err)?;
                }
            }
            if n.removed {
                tx.execute("UPDATE channel_rooms SET state_json=json_set(state_json,'$.health','blocked','$.verified',json('false'),'$.error','bot_removed') WHERE channel_id=?1 AND external_id=?2",
                    params![n.channel_id, n.chat_id]).map_err(err)?;
            }
            Ok(())
        })?;
        Ok(HookResult::Succeeded)
    }
    async fn allowed(&self, r: &SendRequest) -> Result<Option<&'static str>, KError> {
        let c = self.core.db.get().map_err(err)?;
        let channel = match Self::channel_tx(&c, r.channel_id) {
            Ok(c) if c.enabled => c,
            _ => return Ok(Some("channel_disabled")),
        };
        if !admin_exists(&c, channel.owner_user_id)? {
            return Ok(Some("owner_permission_changed"));
        }
        if r.purpose == "reply" {
            return Ok((!r
                .sender_user_id
                .as_ref()
                .is_some_and(|id| channel.config.admin_user_ids.contains(id)))
            .then_some("not_authorized"));
        }
        let room = match r.room_id.map(|id| Self::room_tx(&c, id)).transpose() {
            Ok(Some(v)) => v,
            _ => return Ok(Some("room_deleted")),
        };
        if room.channel_id != r.channel_id {
            return Ok(Some("target_changed"));
        }
        if r.purpose == "test" {
            return Ok(None);
        }
        if !room.enabled {
            return Ok(Some("room_disabled"));
        }
        let sub = match r
            .subscription_id
            .map(|id| Self::subscription_tx(&c, id))
            .transpose()
        {
            Ok(Some(v)) => v,
            _ => return Ok(Some("subscription_deleted")),
        };
        if !sub.enabled
            || sub.room_id != room.id
            || Some(sub.revision) != r.revision
            || !admin_exists(&c, sub.creator_id)?
        {
            return Ok(Some("subscription_changed"));
        }
        let Some(id) = r.item_id else {
            return Ok(Some("item_missing"));
        };
        let Some(pic) = picture(&c, id)? else {
            return Ok(Some("item_deleted"));
        };
        if Some(&pic.hash) != r.item_hash.as_ref() {
            return Ok(Some("item_changed"));
        }
        if pic.diff_cover_id.is_some_and(|cover| cover != id) {
            return Ok(Some("not_diff_cover"));
        }
        match matches(&c, id, &sub.condition, &self.core.config) {
            Ok(true) => Ok(None),
            Ok(false) => Ok(Some("condition_changed")),
            Err(KError::BadRequest(_)) => Ok(Some("invalid_tags")),
            Err(e) => Err(e),
        }
    }
    pub(super) async fn send(&self, e: &Event, ctx: &EventContext) -> Result<HookResult, KError> {
        let EventPayload::ChannelSendRequested(r) = &e.payload else {
            return Ok(HookResult::Skipped("wrong_event"));
        };
        let mut progress: Progress = ctx.load()?;
        if progress
            .parts
            .iter()
            .any(|p| p.state == "sending" || p.state == "unknown")
        {
            for part in &mut progress.parts {
                if part.state == "sending" {
                    part.state = "unknown".into();
                }
            }
            ctx.transaction(|tx| {
                ctx.save(
                    tx,
                    serde_json::to_value(&progress)?,
                    json!({"reason":"unknown"}),
                )
            })?;
            return Ok(HookResult::Suspend("unknown"));
        }
        if !progress.parts.is_empty() && progress.index >= progress.parts.len() {
            return Ok(HookResult::Succeeded);
        }
        let expired = ctx.expires_at.is_some_and(|t| t <= now_ms());
        let reason = if expired {
            Some("expired")
        } else if self.media_changed(r, &progress)? {
            Some("diff_group_changed")
        } else {
            self.allowed(r).await?
        };
        if let Some(reason) = reason {
            ctx.transaction(|tx| {
                if progress.parts.iter().all(|p| p.state != "confirmed") {
                    tx.execute(
                        "UPDATE internal_events SET dedupe_key=NULL,retain=0 WHERE id=?1",
                        [&ctx.event_id],
                    )
                    .map_err(err)?;
                }
                ctx.save(
                    tx,
                    serde_json::to_value(&progress)?,
                    json!({"reason":reason}),
                )
            })?;
            return Ok(HookResult::Skipped(reason));
        }
        let permit = {
            let mut locks = self.core.sending.lock().unwrap_or_else(|e| e.into_inner());
            if !locks.insert(r.channel_id) {
                return Ok(HookResult::Defer(now_ms() + 250, "bot_busy"));
            }
            SendPermit {
                core: self.core.clone(),
                id: r.channel_id,
            }
        };
        let channel = self.channel(r.channel_id)?;
        let adapter = match self.core.adapters.get(&channel.provider) {
            Ok(adapter) => adapter,
            Err(_) => return Ok(HookResult::Suspend("provider_unavailable")),
        };
        let (default_bot_cooldown, default_room_cooldown) = adapter.cooldown_ms();
        let pacing: crate::common::env::TelegramPacingConfig = ctx
            .execution_config
            .get("telegram_pacing")
            .cloned()
            .map(serde_json::from_value)
            .transpose()
            .map_err(|_| bad("invalid Telegram pacing"))?
            .unwrap_or_default();
        pacing.validate().map_err(bad)?;
        let pacing = &pacing;
        let is_telegram = channel.provider == "telegram";
        let bot_cooldown = if is_telegram {
            pacing.bot_interval_ms as i64
        } else {
            default_bot_cooldown
        };
        let room_cooldown = if is_telegram {
            pacing.chat_interval_ms as i64
        } else {
            default_room_cooldown
        };
        let room = r.room_id.map(|id| self.room(id)).transpose()?;
        if r.purpose == "distribution" && room.as_ref().is_some_and(|v| !v.state.verified) {
            return Ok(HookResult::Suspend("room_unverified"));
        }
        if channel.state.error.as_deref() == Some("auth_error") {
            return Ok(HookResult::Suspend("auth_error"));
        }
        let chat_id = room
            .as_ref()
            .map(|room| room.external_id.as_str())
            .unwrap_or(&r.chat_id);
        let chat_due = if is_telegram {
            let c = self.core.db.get().map_err(err)?;
            pacing::state(&c, r.channel_id, chat_id)?.0
        } else {
            room.as_ref()
                .map(|room| room.state.cooldown_until)
                .unwrap_or(0)
        };
        let due = channel.state.cooldown_until.max(chat_due);
        if due > now_ms() {
            return Ok(HookResult::Defer(due, "send_pacing"));
        }
        if progress.parts.is_empty() {
            let media = if let Some(id) = r.item_id {
                let c = self.core.db.get().map_err(err)?;
                distribution_media(&c, id)?
            } else {
                Vec::new()
            };
            progress.parts = match adapter.plan(r, &media) {
                Ok(parts) => parts,
                Err(KError::BadRequest(_)) => {
                    return Ok(HookResult::PermanentFailure("message_too_large"));
                }
                Err(error) => return Err(error),
            };
        }
        let index = progress.index;
        let part = &progress.parts[index];
        let media = adapter.media_items(r, part)?;
        let mut files = Vec::new();
        let mut total = 0;
        for item in &media {
            let file = match self.load_media(r, item) {
                Ok(file) => file,
                Err(KError::BadRequest(_)) => {
                    return Ok(HookResult::PermanentFailure("media_unsupported"));
                }
                Err(_) => return Ok(HookResult::PermanentFailure("media_unavailable")),
            };
            total += file.bytes.len();
            if total > 50 * 1024 * 1024 {
                return Ok(HookResult::PermanentFailure("media_batch_too_large"));
            }
            files.push(file);
        }
        let target = Target {
            chat_id: room
                .as_ref()
                .map(|room| room.external_id.as_str())
                .unwrap_or(&r.chat_id),
            thread_id: room
                .as_ref()
                .map(|room| room.sub_id.as_str())
                .unwrap_or(&r.thread_id),
        };
        let prepared = match adapter.prepare(r, part, target, files) {
            Ok(prepared) => prepared,
            Err(KError::BadRequest(_)) => {
                return Ok(HookResult::PermanentFailure("invalid_target_or_message"));
            }
            Err(error) => return Err(error),
        };
        let token = match self.token(r.channel_id) {
            Ok(t) => t,
            Err(_) => return Ok(HookResult::Suspend("credentials_unavailable")),
        };
        // Recheck after media preparation, immediately before making an external request.
        let reason = if ctx.expires_at.is_some_and(|time| time <= now_ms()) {
            Some("expired")
        } else if self.media_changed(r, &progress)? {
            Some("diff_group_changed")
        } else {
            self.allowed(r).await?
        };
        if let Some(reason) = reason {
            ctx.transaction(|tx| {
                if progress.parts.iter().all(|part| part.state != "confirmed") {
                    tx.execute(
                        "UPDATE internal_events SET dedupe_key=NULL,retain=0 WHERE id=?1",
                        [&ctx.event_id],
                    )
                    .map_err(err)?;
                }
                ctx.save(
                    tx,
                    serde_json::to_value(&progress)?,
                    json!({"reason": reason}),
                )
            })?;
            return Ok(HookResult::Skipped(reason));
        }
        progress.parts[index].state = "sending".into();
        let reserved = ctx.transaction(|tx| {
            let now = now_ms();
            let mut state = Self::channel_tx(tx, r.channel_id)?.state;
            if state.cooldown_until > now {
                return Ok(Some(state.cooldown_until));
            }
            if is_telegram {
                let count = if progress.parts[index].method == "sendMediaGroup" {
                    progress.parts[index].media.len()
                } else {
                    1
                };
                let due = pacing::reserve(tx, r.channel_id, chat_id, now, count, pacing)?;
                if due > now {
                    return Ok(Some(due));
                }
            }
            let weight = if is_telegram && progress.parts[index].method == "sendMediaGroup" {
                progress.parts[index].media.len().max(1) as i64
            } else {
                1
            };
            state.cooldown_until = now.saturating_add(bot_cooldown.saturating_mul(weight));
            tx.execute(
                "UPDATE message_channels SET state_json=?1 WHERE id=?2",
                params![serde_json::to_string(&state)?, r.channel_id],
            )
            .map_err(err)?;
            if let Some(room) = &room {
                let mut state = Self::room_tx(tx, room.id)?.state;
                state.cooldown_until = now_ms() + room_cooldown;
                tx.execute(
                    "UPDATE channel_rooms SET state_json=?1 WHERE id=?2",
                    params![serde_json::to_string(&state)?, room.id],
                )
                .map_err(err)?;
            }
            ctx.save(
                tx,
                serde_json::to_value(&progress)?,
                json!({"state":"sending","attempt_token":Uuid::new_v4().to_string()}),
            )?;
            Ok(None)
        })?;
        if let Some(due) = reserved {
            return Ok(HookResult::Defer(due, "send_pacing"));
        }
        let result = adapter.send(&token, &progress.parts[index], prepared).await;
        let mut rate_limit = None;
        let outcome = match result {
            Ok(messages) => {
                if is_telegram {
                    ctx.transaction(|tx| {
                        pacing::success(tx, r.channel_id, chat_id, now_ms(), pacing)
                    })?;
                }
                progress.parts[index].state = "confirmed".into();
                progress.parts[index].message_id = messages.first().cloned();
                progress.parts[index].message_ids = messages;
                progress.index += 1;
                if r.purpose == "test" {
                    if let Some(room) = &room {
                        ctx.transaction(|tx| {
                            let mut state = Self::room_tx(tx, room.id)?.state;
                            state.verified = true;
                            state.health = "sent".into();
                            state.error = None;
                            tx.execute(
                                "UPDATE channel_rooms SET state_json=?1 WHERE id=?2",
                                params![serde_json::to_string(&state)?, room.id],
                            )
                            .map_err(err)?;
                            Ok(())
                        })?;
                    }
                }
                if progress.index == progress.parts.len() {
                    HookResult::Succeeded
                } else {
                    HookResult::Continue(now_ms() + room_cooldown)
                }
            }
            Err(error) => {
                if is_telegram && error.retry_after.is_none() {
                    ctx.transaction(|tx| pacing::failure(tx, r.channel_id, chat_id))?;
                }
                if error.unknown {
                    progress.parts[index].state = "unknown".into();
                    HookResult::Suspend("unknown")
                } else {
                    progress.parts[index].state = "pending".into();
                    if let Some(delay) = error.retry_after {
                        let now = now_ms();
                        let until = now
                            .saturating_add(delay.saturating_mul(1000))
                            .saturating_add(if is_telegram {
                                pacing.retry_margin_ms as i64
                            } else {
                                0
                            });
                        rate_limit = Some((delay, until));
                        ctx.transaction(|tx| {
                            if is_telegram {
                                pacing::rate_limited(
                                    tx,
                                    r.channel_id,
                                    chat_id,
                                    until,
                                    now,
                                    pacing,
                                )?;
                            }
                            let mut state = Self::channel_tx(tx, r.channel_id)?.state;
                            state.cooldown_until = state.cooldown_until.max(until);
                            tx.execute(
                                "UPDATE message_channels SET state_json=?1 WHERE id=?2",
                                params![serde_json::to_string(&state)?, r.channel_id],
                            )
                            .map_err(err)?;
                            ctx.save(tx, serde_json::to_value(&progress)?, json!({"reason":"rate_limited","retry_after_seconds":delay,"next_attempt_at":until}))?;
                            Ok(())
                        })?;
                        log::info!(
                            "telegram send rate limited: method={} retry_after_seconds={} next_attempt_at={}",
                            progress.parts[index].method,
                            delay,
                            until
                        );
                        HookResult::Defer(until, "rate_limited")
                    } else if error.code == "auth_error" {
                        ctx.transaction(|tx| {
                            let current = Self::channel_tx(tx, r.channel_id)?;
                            if current.version == channel.version {
                                let mut state = current.state;
                                state.error = Some("auth_error".into());
                                state.health = "error".into();
                                tx.execute(
                                    "UPDATE message_channels SET state_json=?1 WHERE id=?2",
                                    params![serde_json::to_string(&state)?, r.channel_id],
                                )
                                .map_err(err)?;
                            }
                            Ok(())
                        })?;
                        HookResult::Suspend("auth_error")
                    } else if error.code == "forbidden" {
                        if let Some(room) = &room {
                            ctx.transaction(|tx| {
                                let mut state = Self::room_tx(tx, room.id)?.state;
                                state.error = Some("forbidden".into());
                                state.health = "blocked".into();
                                state.verified = false;
                                tx.execute(
                                    "UPDATE channel_rooms SET state_json=?1 WHERE id=?2",
                                    params![serde_json::to_string(&state)?, room.id],
                                )
                                .map_err(err)?;
                                Ok(())
                            })?;
                        }
                        HookResult::Suspend("forbidden")
                    } else if ["invalid_target_or_message", "invalid_request"].contains(&error.code)
                    {
                        HookResult::PermanentFailure(error.code)
                    } else {
                        HookResult::Retryable(error.code)
                    }
                }
            }
        };
        let messages: Vec<_> = progress
            .parts
            .iter()
            .flat_map(|p| {
                if p.message_ids.is_empty() {
                    p.message_id.clone().into_iter().collect()
                } else {
                    p.message_ids.clone()
                }
            })
            .collect();
        ctx.transaction(|tx|ctx.save(tx,serde_json::to_value(&progress)?,json!({"message_ids":messages,"completed_steps":progress.index,"total_steps":progress.parts.len(),"recovered":ctx.interrupted,"retry_after_seconds":rate_limit.map(|v| v.0),"next_attempt_at":rate_limit.map(|v| v.1)})))?;
        drop(permit);
        Ok(outcome)
    }
    #[cfg(test)]
    pub fn preview(&self, f: &SubscriptionForm, item_id: i64) -> Result<Value, KError> {
        self.preview_for(f, item_id, None)
    }
    pub fn preview_for(
        &self,
        f: &SubscriptionForm,
        item_id: i64,
        subscription_id: Option<i64>,
    ) -> Result<Value, KError> {
        validate_condition(&f.condition)?;
        validate_template(&f.template)?;
        let c = self.core.db.get().map_err(err)?;
        let room = Self::room_tx(&c, f.room_id)?;
        let pic = picture(&c, item_id)?.ok_or_else(|| bad("图片不存在或不是活动图片"))?;
        let media = distribution_media(&c, item_id)?;
        let yes = matches(&c, item_id, &f.condition, &self.core.config)?;
        let text = render(&c, &pic, &f.template)?;
        let channel = Self::channel_tx(&c, room.channel_id)?;
        let request = SendRequest {
            channel_id: channel.id,
            room_id: Some(room.id),
            subscription_id,
            revision: None,
            item_id: Some(item_id),
            item_hash: Some(pic.hash.clone()),
            chat_id: room.external_id.clone(),
            thread_id: room.sub_id.clone(),
            text: text.clone(),
            media_mode: if f
                .triggers
                .iter()
                .any(|trigger| trigger == "items_imported_created")
            {
                "original".into()
            } else {
                f.media_mode.clone()
            },
            purpose: "distribution".into(),
            sender_user_id: None,
        };
        let steps = self
            .core
            .adapters
            .get(&channel.provider)?
            .plan(&request, &media)?
            .len();
        let duplicate = if let Some(id) = subscription_id {
            Self::subscription_tx(&c, id)?;
            c.query_row(
                "SELECT EXISTS(SELECT 1 FROM internal_events WHERE dedupe_key=?1)",
                [format!("send:{id}:{}:{item_id}", f.room_id)],
                |r| r.get::<_, bool>(0),
            )
            .map_err(err)?
        } else {
            false
        };
        Ok(
            json!({"matches":yes,"text":text,"room_id":room.id,"media_mode":request.media_mode,"steps":steps,"item_ids":media.iter().map(|item|item.id).collect::<Vec<_>>(),"duplicate":duplicate}),
        )
    }
    pub fn test_room(&self, id: i64, actor: i32, key: &str) -> Result<(), KError> {
        if key.is_empty() || key.len() > 100 {
            return Err(bad("需要幂等请求ID"));
        }
        let room = self.room(id)?;
        let request = SendRequest {
            channel_id: room.channel_id,
            room_id: Some(room.id),
            subscription_id: None,
            revision: None,
            item_id: None,
            item_hash: None,
            chat_id: room.external_id,
            thread_id: room.sub_id,
            text: "拾绘 Picfolio：频道测试消息。".into(),
            media_mode: "text".into(),
            purpose: "test".into(),
            sender_user_id: None,
        };
        let mut c = self.core.db.get().map_err(err)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        self.events.enqueue_tx(
            &tx,
            Uuid::new_v4(),
            actor,
            EventPayload::ChannelSendRequested(request),
            EventOptions {
                trigger_at: Some(now_ms()),
                dedupe_key: Some(format!("test:{id}:{actor}:{key}")),
                expires_at: Some(now_ms() + 300000),
                ..Default::default()
            },
        )?;
        tx.commit().map_err(err)?;
        self.events.wake();
        Ok(())
    }
    pub fn event_records(&self, q: &Query) -> Result<Page<Value>, KError> {
        let (p, n, offset) = page(q);
        let c = self.core.db.get().map_err(err)?;
        let filter = "history_hidden_at IS NULL AND kind LIKE 'channel_%' AND (?1 IS NULL OR COALESCE(json_extract(payload_json,'$.ChannelSendRequested.channel_id'),json_extract(payload_json,'$.ChannelCommandReceived.channel_id'),json_extract(payload_json,'$.ChannelPlatformNoticeReceived.channel_id'))=?1) AND (?2 IS NULL OR json_extract(payload_json,'$.ChannelSendRequested.room_id')=?2) AND (?3 IS NULL OR json_extract(payload_json,'$.ChannelSendRequested.subscription_id')=?3) AND (?4 IS NULL OR status=?4)";

        let total = c
            .query_row(
                &format!("SELECT COUNT(*) FROM internal_events WHERE {filter}"),
                params![q.channel_id, q.room_id, q.subscription_id, q.status],
                |r| r.get::<_, i64>(0),
            )
            .map_err(err)?;
        let queued_sends: i64 = c.query_row(
            "SELECT COUNT(*) FROM internal_events WHERE kind='channel_send_requested' AND status IN ('pending','retrying') AND (?1 IS NULL OR json_extract(payload_json,'$.ChannelSendRequested.channel_id')=?1) AND (?2 IS NULL OR json_extract(payload_json,'$.ChannelSendRequested.room_id')=?2) AND (?3 IS NULL OR json_extract(payload_json,'$.ChannelSendRequested.subscription_id')=?3)",
            params![q.channel_id, q.room_id, q.subscription_id], |row| row.get(0),
        ).map_err(err)?;
        let mut stmt=c.prepare(&format!("SELECT id,kind,status,payload_json,consumers_json,retry_count,created_at,next_attempt_at,last_error_code,version,expires_at FROM internal_events WHERE {filter} ORDER BY created_at DESC,id DESC LIMIT {n} OFFSET {offset}")).map_err(err)?;
        let rows = stmt
            .query_map(
                params![q.channel_id, q.room_id, q.subscription_id, q.status],
                |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                        r.get::<_, String>(3)?,
                        r.get::<_, String>(4)?,
                        r.get::<_, i64>(5)?,
                        r.get::<_, i64>(6)?,
                        r.get::<_, Option<i64>>(7)?,
                        r.get::<_, Option<String>>(8)?,
                        r.get::<_, i64>(9)?,
                        r.get::<_, Option<i64>>(10)?,
                    ))
                },
            )
            .map_err(err)?;
        let mut items = Vec::new();
        for row in rows {
            let (
                id,
                kind,
                status,
                payload,
                consumers,
                retries,
                created,
                next,
                error,
                version,
                expires,
            ) = row.map_err(err)?;
            let raw: Value = serde_json::from_str(&payload)?;
            let archived = raw
                .pointer("/ChannelSendRequested/archived")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let payload: EventPayload = serde_json::from_value(raw)?;
            let cs: Vec<Consumer> = serde_json::from_str(&consumers)?;
            let mut actions = vec![];
            if matches!(status.as_str(), "failed" | "waiting") {
                if error.as_deref() == Some("unknown") {
                    actions.extend(["resolve_sent", "resolve_retry"]);
                } else {
                    actions.push("retry");
                }
            }
            if matches!(
                status.as_str(),
                "pending" | "processing" | "retrying" | "waiting" | "failed"
            ) {
                actions.push("cancel");
            }
            if archived {
                actions.retain(|a| *a != "retry" && *a != "resolve_retry");
            }
            let mut partial = false;
            let mut unknown = false;
            for consumer in &cs {
                if let Some(parts) = consumer.progress.get("parts").and_then(Value::as_array) {
                    let sent = parts
                        .iter()
                        .filter(|part| {
                            part.get("state").and_then(Value::as_str) == Some("confirmed")
                        })
                        .count();
                    partial |= sent > 0 && sent < parts.len();
                    unknown |= parts.iter().any(|part| {
                        matches!(
                            part.get("state").and_then(Value::as_str),
                            Some("unknown" | "sending")
                        )
                    });
                }
            }
            let display_status = if unknown {
                "unknown"
            } else if partial {
                "partial"
            } else {
                &status
            };
            let target = match payload {
                EventPayload::ChannelSendRequested(v) => {
                    json!({"channel_id":v.channel_id,"room_id":v.room_id,"subscription_id":v.subscription_id,"item_id":v.item_id,"purpose":v.purpose,"text":v.text})
                }
                EventPayload::ChannelCommandReceived(v) => {
                    json!({"channel_id":v.channel_id,"chat_id":v.chat_id,"thread_id":v.thread_id,"sender_user_id":v.sender_user_id,"sender_name":v.sender_name,"command":v.text})
                }
                EventPayload::ChannelPlatformNoticeReceived(v) => {
                    json!({"channel_id":v.channel_id,"chat_id":v.chat_id})
                }
                _ => Value::Null,
            };
            items.push(json!({
                "id": id, "kind": kind, "status": status, "display_status": display_status,
                "target": target, "consumers": cs, "retry_count": retries, "created_at": created,
                "next_attempt_at": next, "error": error, "version": version, "expires_at": expires,
                "allowed_operations": actions, "archived": archived
            }));
        }
        Ok(Page {
            items,
            total,
            page: p,
            page_size: n,
            queued_sends: Some(queued_sends),
        })
    }
    pub fn clear_completed_events(&self, q: &Query) -> Result<usize, KError> {
        let c = self.core.db.get().map_err(err)?;
        c.execute(
            "UPDATE internal_events SET history_hidden_at=?1 WHERE history_hidden_at IS NULL AND kind LIKE 'channel_%' AND status IN ('succeeded','skipped') AND COALESCE(last_error_code,'') <> 'unknown' AND NOT EXISTS (SELECT 1 FROM json_each(internal_events.consumers_json) consumer JOIN json_each(consumer.value,'$.progress.parts') part WHERE json_extract(part.value,'$.state') IN ('unknown','sending')) AND (?2 IS NULL OR COALESCE(json_extract(payload_json,'$.ChannelSendRequested.channel_id'),json_extract(payload_json,'$.ChannelCommandReceived.channel_id'),json_extract(payload_json,'$.ChannelPlatformNoticeReceived.channel_id'))=?2) AND (?3 IS NULL OR json_extract(payload_json,'$.ChannelSendRequested.room_id')=?3) AND (?4 IS NULL OR json_extract(payload_json,'$.ChannelSendRequested.subscription_id')=?4) AND (?5 IS NULL OR status=?5)",
            params![now_ms(), q.channel_id, q.room_id, q.subscription_id, q.status],
        ).map_err(err)
    }
    pub fn event_action(&self, id: &str, version: i64, action: &str) -> Result<(), KError> {
        let mut c = self.core.db.get().map_err(err)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        crate::events::control_tx(&tx, id, version, action)?;
        tx.commit().map_err(err)?;
        self.events.wake();
        Ok(())
    }
}
