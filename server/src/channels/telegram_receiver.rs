use super::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
pub struct ReceiverRuntime {
    stop: Arc<AtomicBool>,
}
impl Drop for ReceiverRuntime {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
impl ChannelService {
    pub fn start_receivers(&self) -> ReceiverRuntime {
        let stop = Arc::new(AtomicBool::new(false));
        let shutdown = stop.clone();
        let service = self.clone();
        actix_web::rt::spawn(async move {
            let mut tasks: std::collections::HashMap<i64, actix_web::rt::task::JoinHandle<()>> =
                std::collections::HashMap::new();
            while !shutdown.load(Ordering::Acquire) {
                tasks.retain(|_, t| !t.is_finished());
                let ids = service.active_channels().unwrap_or_default();
                for id in ids {
                    if tasks.contains_key(&id) {
                        continue;
                    }
                    let s = service.clone();
                    let stop = shutdown.clone();
                    tasks.insert(
                        id,
                        actix_web::rt::spawn(async move {
                            s.receive_loop(id, stop).await;
                        }),
                    );
                }
                actix_web::rt::time::sleep(Duration::from_secs(2)).await;
            }
            for (_, task) in tasks {
                task.abort();
            }
        });
        ReceiverRuntime { stop }
    }
    fn active_channels(&self) -> Result<Vec<i64>, KError> {
        let c = self.core.db.get().map_err(err)?;
        let mut stmt=c.prepare("SELECT id FROM message_channels WHERE provider='telegram' AND enabled=1 AND deleted_at IS NULL AND COALESCE(json_extract(state_json,'$.error'),'') NOT IN ('auth_error','webhook_conflict','receiver_conflict') ORDER BY id LIMIT 32").map_err(err)?;
        stmt.query_map([], |r| r.get(0))
            .map_err(err)?
            .collect::<Result<_, _>>()
            .map_err(err)
    }
    fn receiver_claim(
        &self,
        id: i64,
        owner: &str,
        expected: Option<i64>,
    ) -> Result<Option<(Channel, String)>, KError> {
        let channel;
        {
            let mut c = self.core.db.get().map_err(err)?;
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(err)?;
            let mut ch = Self::channel_tx(&tx, id)?;
            if ch.provider != "telegram"
                || !ch.enabled
                || expected.is_some_and(|g| g != ch.state.generation)
            {
                return Ok(None);
            }
            if ch.state.receiver_owner.as_deref() != Some(owner)
                && ch.state.receiver_until > now_ms()
            {
                return Ok(None);
            }
            if ch.state.receiver_owner.as_deref() != Some(owner) {
                ch.state.generation += 1;
            }
            ch.state.receiver_owner = Some(owner.into());
            ch.state.receiver_until = now_ms() + 60000;
            tx.execute(
                "UPDATE message_channels SET state_json=?1 WHERE id=?2",
                params![serde_json::to_string(&ch.state)?, id],
            )
            .map_err(err)?;
            tx.commit().map_err(err)?;
            channel = ch;
        }
        let token = self.token(id)?;
        Ok(Some((channel, token)))
    }
    async fn receive_loop(&self, id: i64, stop: Arc<AtomicBool>) {
        let owner = Uuid::new_v4().to_string();
        let Some((first, token)) = self.receiver_claim(id, &owner, None).ok().flatten() else {
            return;
        };
        let generation = first.state.generation;
        let webhook = self
            .core
            .telegram_api
            .request(&token, "getWebhookInfo", json!({}), None)
            .await;
        if webhook
            .as_ref()
            .ok()
            .and_then(|v| v.get("url"))
            .and_then(Value::as_str)
            .is_some_and(|v| !v.is_empty())
        {
            let _ = self.update_channel_state(id, |s| {
                if s.receiver_owner.as_deref() == Some(&owner) && s.generation == generation {
                    s.error = Some("webhook_conflict".into());
                    s.health = "error".into();
                }
            });
            return;
        }
        let mut backoff = 1;
        while !stop.load(Ordering::Acquire) {
            let Some((channel, token)) = self
                .receiver_claim(id, &owner, Some(generation))
                .ok()
                .flatten()
            else {
                break;
            };
            let request=self.core.telegram_api.request(&token,"getUpdates",json!({"offset":channel.state.offset,"timeout":25,"limit":50,"allowed_updates":["message","channel_post","my_chat_member"]}),None);
            tokio::pin!(request);
            let result = loop {
                tokio::select! {result=&mut request=>break Some(result),_=actix_web::rt::time::sleep(Duration::from_secs(15))=>{if stop.load(Ordering::Acquire)||self.receiver_claim(id,&owner,Some(generation)).ok().flatten().is_none(){break None;}}}
            };
            let Some(result) = result else {
                break;
            };
            match result {
                Ok(updates) => {
                    let Some(updates) = updates.as_array() else {
                        break;
                    };
                    if self
                        .persist_updates(id, &owner, generation, updates)
                        .is_err()
                    {
                        break;
                    }
                    backoff = 1;
                }
                Err(error) => {
                    let permanent = ["auth_error", "receiver_conflict"].contains(&error.code);
                    let _ = self.update_channel_state(id, |s| {
                        if s.receiver_owner.as_deref() == Some(&owner) && s.generation == generation
                        {
                            s.error = Some(error.code.into());
                            s.health = "error".into();
                        }
                    });
                    if permanent {
                        break;
                    }
                    actix_web::rt::time::sleep(Duration::from_secs(
                        error.retry_after.map(|s| s as u64).unwrap_or(backoff),
                    ))
                    .await;
                    backoff = (backoff * 2).min(60);
                }
            }
        }
        let _ = self.update_channel_state(id, |s| {
            if s.receiver_owner.as_deref() == Some(&owner) && s.generation == generation {
                s.receiver_owner = None;
                s.receiver_until = 0;
            }
        });
    }
    pub(super) fn persist_updates(
        &self,
        id: i64,
        owner: &str,
        generation: i64,
        updates: &[Value],
    ) -> Result<(), KError> {
        let mut c = self.core.db.get().map_err(err)?;
        let tx = c
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(err)?;
        let channel = Self::channel_tx(&tx, id)?;
        if !channel.enabled
            || channel.state.receiver_owner.as_deref() != Some(owner)
            || channel.state.generation != generation
        {
            return Err(KError::Conflict("Receiver changed".into()));
        }
        let mut state = channel.state.clone();
        for update in updates {
            let update_id = update
                .get("update_id")
                .and_then(Value::as_i64)
                .ok_or_else(|| bad("Invalid update ID"))?;
            if update_id < state.offset {
                continue;
            }
            if let Some(payload) = normalize(id, &channel.state.username, update) {
                let kind = payload.kind().as_str();
                self.events.enqueue_tx(
                    &tx,
                    Uuid::new_v4(),
                    channel.owner_user_id,
                    payload,
                    EventOptions {
                        trigger_at: Some(now_ms()),
                        dedupe_key: Some(format!("telegram:{id}:{kind}:{update_id}")),
                        expires_at: Some(now_ms() + 300000),
                        ..Default::default()
                    },
                )?;
            }
            state.offset = state.offset.max(update_id.saturating_add(1));
        }
        state.health = "ready".into();
        state.error = None;
        tx.execute(
            "UPDATE message_channels SET state_json=?1 WHERE id=?2",
            params![serde_json::to_string(&state)?, id],
        )
        .map_err(err)?;
        tx.commit().map_err(err)?;
        self.events.wake();
        Ok(())
    }
}
pub(super) fn normalize(channel_id: i64, username: &str, update: &Value) -> Option<EventPayload> {
    let update_id = id_string(update.get("update_id"))?;
    if let Some(member) = update.get("my_chat_member") {
        let status = member.pointer("/new_chat_member/status")?.as_str()?;
        return Some(EventPayload::ChannelPlatformNoticeReceived(Notice {
            channel_id,
            update_id,
            chat_id: id_string(member.pointer("/chat/id"))?,
            migrated_to: None,
            removed: ["left", "kicked"].contains(&status),
        }));
    }
    let m = update
        .get("message")
        .or_else(|| update.get("channel_post"))?;
    if m.pointer("/from/is_bot").and_then(Value::as_bool) == Some(true) {
        return None;
    }
    let chat_id = id_string(m.pointer("/chat/id"))?;
    if let Some(to) = id_string(m.get("migrate_to_chat_id")) {
        return Some(EventPayload::ChannelPlatformNoticeReceived(Notice {
            channel_id,
            update_id,
            chat_id,
            migrated_to: Some(to),
            removed: false,
        }));
    }
    if m.get("forward_origin").is_some() {
        return None;
    }
    let text = m.get("text")?.as_str()?.trim();
    if text.len() > 2048 {
        return None;
    }
    let thread = id_string(m.get("message_thread_id")).unwrap_or_default();
    let chat_kind = m.pointer("/chat/type")?.as_str()?;
    let prefix = format!("@{username} ");
    let text = if text.to_lowercase().starts_with(&prefix.to_lowercase()) {
        &text[prefix.len()..]
    } else {
        text
    };
    if !text.starts_with('/') {
        return None;
    }
    let first = text.split_whitespace().next()?;
    let (command, suffix) = first
        .split_once('@')
        .map(|(c, s)| (c, Some(s)))
        .unwrap_or((first, None));
    if !["/id", "/help"].contains(&command) {
        return None;
    }
    let directed = if chat_kind == "private" {
        suffix.is_none_or(|s| s.eq_ignore_ascii_case(username))
    } else {
        suffix.is_some_and(|s| s.eq_ignore_ascii_case(username))
            || m.get("text")
                .and_then(Value::as_str)
                .is_some_and(|s| s.trim().to_lowercase().starts_with(&prefix.to_lowercase()))
    };
    let sender = if m.get("sender_chat").is_some() {
        None
    } else {
        id_string(m.pointer("/from/id"))
    };
    Some(EventPayload::ChannelCommandReceived(Command {
        channel_id,
        update_id,
        sender_user_id: sender,
        sender_name: m
            .pointer("/from/first_name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .chars()
            .take(100)
            .collect(),
        chat_id,
        thread_id: thread.clone(),
        chat_kind: if !thread.is_empty() {
            "topic"
        } else if chat_kind == "supergroup" {
            "group"
        } else {
            chat_kind
        }
        .into(),
        text: text.into(),
        directed,
        received_at: m
            .get("date")
            .and_then(Value::as_i64)
            .map(|s| s.saturating_mul(1000))
            .unwrap_or_else(now_ms),
    }))
}
