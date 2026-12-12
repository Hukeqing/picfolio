//! First-version Telegram connection/room management. Other providers must supply their own validation and lifecycle.
use super::*;
impl ChannelService {
    pub async fn save_channel(
        &self,
        id: Option<i64>,
        actor: i32,
        f: ChannelForm,
    ) -> Result<Channel, KError> {
        valid_name(&f.name)?;
        if f.admin_user_ids.len() > 100 || f.admin_user_ids.iter().any(|s| !identifier(s)) {
            return Err(bad("管理员必须是Telegram用户数字ID，最多100个"));
        }
        let old = id.map(|id| self.channel(id)).transpose()?;
        if old
            .as_ref()
            .is_some_and(|channel| channel.provider != "telegram")
        {
            return Err(bad("该管理接口仅支持Telegram"));
        }
        let mut state = old.as_ref().map(|x| x.state.clone()).unwrap_or_default();
        let token = f.token.as_deref().filter(|t| !t.is_empty());
        let external = if let Some(token) = token {
            validate_token(token)?;
            let me = self
                .core
                .telegram_api
                .request(token, "getMe", json!({}), None)
                .await
                .map_err(api_error)?;
            if me.get("is_bot").and_then(Value::as_bool) != Some(true) {
                return Err(bad("该凭据不是Bot"));
            }
            state.username = me
                .get("username")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .into();
            let bot = id_string(me.get("id")).ok_or_else(|| bad("Bot identity missing"))?;
            if old.as_ref().is_some_and(|o| o.external_bot_id != bot) {
                return Err(bad("Token属于另一个Bot，请新建渠道"));
            }
            state.health = "unchecked".into();
            state.error = None;
            bot
        } else {
            old.as_ref()
                .map(|c| c.external_bot_id.clone())
                .ok_or_else(|| bad("需要Bot Token"))?
        };
        let config = ChannelConfig {
            admin_user_ids: f
                .admin_user_ids
                .into_iter()
                .collect::<std::collections::BTreeSet<_>>()
                .into_iter()
                .collect(),
        };
        let new_id;
        {
            let mut c = self.core.db.get().map_err(err)?;
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(err)?;
            if f.enabled {
                let count:i64=tx.query_row("SELECT COUNT(*) FROM message_channels WHERE enabled=1 AND deleted_at IS NULL AND id!=?1",[id.unwrap_or(0)],|r|r.get(0)).map_err(err)?;
                if count >= 32 {
                    return Err(bad("最多启用32个渠道"));
                }
            }
            if let Some(id) = id {
                let current = Self::channel_tx(&tx, id)?;
                if Some(current.version) != f.expected_version {
                    return Err(KError::Conflict("Channel changed".into()));
                }
                tx.execute("UPDATE message_channels SET name=?1,enabled=?2,config_json=?3,version=version+1,updated_at=?4 WHERE id=?5",params![f.name.trim(),f.enabled,serde_json::to_string(&config)?,now_ms(),id]).map_err(err)?;
                if token.is_some() {
                    let mut current_state = current.state;
                    current_state.username = state.username;
                    current_state.health = "unchecked".into();
                    current_state.error = None;
                    current_state.generation += 1;
                    current_state.receiver_owner = None;
                    current_state.receiver_until = 0;
                    tx.execute(
                        "UPDATE message_channels SET state_json=?1 WHERE id=?2",
                        params![serde_json::to_string(&current_state)?, id],
                    )
                    .map_err(err)?;
                }
                new_id = id;
            } else {
                let existing:Option<(i64,Option<i64>)>=tx.query_row("SELECT id,deleted_at FROM message_channels WHERE provider='telegram' AND external_bot_id=?1",[&external],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(err)?;
                if let Some((id, deleted)) = existing {
                    if deleted.is_none() {
                        return Err(KError::Conflict("Bot已经配置，不能重复接管".into()));
                    }
                    tx.execute("UPDATE message_channels SET deleted_at=NULL,name=?1,owner_user_id=?2,enabled=?3,config_json=?4,state_json=?5,version=version+1,updated_at=?6 WHERE id=?7",params![f.name.trim(),actor,f.enabled,serde_json::to_string(&config)?,serde_json::to_string(&state)?,now_ms(),id]).map_err(err)?;

                    new_id = id;
                } else {
                    tx.execute("INSERT INTO message_channels (provider,external_bot_id,name,owner_user_id,enabled,encrypted_credentials,config_json,state_json,created_at,updated_at) VALUES ('telegram',?1,?2,?3,?4,'',?5,?6,?7,?7)",params![external,f.name.trim(),actor,f.enabled,serde_json::to_string(&config)?,serde_json::to_string(&state)?,now_ms()]).map_err(err)?;

                    new_id = tx.last_insert_rowid();
                }
            }
            if let Some(t) = token {
                tx.execute(
                    "UPDATE message_channels SET encrypted_credentials=?1 WHERE id=?2",
                    params![self.encrypt("telegram", new_id, t)?, new_id],
                )
                .map_err(err)?;
            }
            tx.commit().map_err(err)?;
        }
        self.channel(new_id)
    }
    pub async fn create_room(&self, mut form: RoomForm) -> Result<Room, KError> {
        if self.channel(form.channel_id)?.provider != "telegram" {
            return Err(bad("该管理接口仅支持Telegram"));
        }
        if form.external_id.starts_with('@') {
            if form.external_id.len() > 100
                || !form.external_id[1..]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'_')
            {
                return Err(bad("公开用户名格式无效"));
            }
            let token = self.token(form.channel_id)?;
            let chat = self
                .core
                .telegram_api
                .request(&token, "getChat", json!({"chat_id":form.external_id}), None)
                .await
                .map_err(api_error)?;
            form.external_id =
                id_string(chat.get("id")).ok_or_else(|| bad("平台没有返回频道ID"))?;
        }
        self.save_room(None, form)
    }
    pub fn save_room(&self, id: Option<i64>, f: RoomForm) -> Result<Room, KError> {
        valid_name(&f.name)?;
        if !["private", "group", "channel", "topic"].contains(&f.kind.as_str())
            || f.external_id.parse::<i64>().is_err()
            || f.external_id == "0"
            || f.external_id.len() > 24
            || f.sub_id.len() > 24
            || (f.kind == "topic" && !identifier(&f.sub_id))
            || (f.kind != "topic" && !f.sub_id.is_empty())
        {
            return Err(bad("请填写有效频道类型、数字chat ID和话题ID"));
        }
        let new_id;
        {
            let mut c = self.core.db.get().map_err(err)?;
            let tx = c
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(err)?;
            Self::channel_tx(&tx, f.channel_id)?;
            if let Some(id) = id {
                let old = Self::room_tx(&tx, id)?;
                if Some(old.version) != f.expected_version {
                    return Err(KError::Conflict("Room changed".into()));
                }
                if old.channel_id != f.channel_id
                    || old.kind != f.kind
                    || old.external_id != f.external_id
                    || old.sub_id != f.sub_id
                {
                    return Err(bad("频道地址不可直接替换，请新建频道"));
                }
                tx.execute("UPDATE channel_rooms SET name=?1,enabled=?2,version=version+1,updated_at=?3 WHERE id=?4",params![f.name.trim(),f.enabled,now_ms(),id]).map_err(err)?;
                new_id = id;
            } else {
                let existing:Option<(i64,Option<i64>)>=tx.query_row("SELECT id,deleted_at FROM channel_rooms WHERE channel_id=?1 AND kind=?2 AND external_id=?3 AND sub_id=?4",params![f.channel_id,f.kind,f.external_id,f.sub_id],|r|Ok((r.get(0)?,r.get(1)?))).optional().map_err(err)?;
                if let Some((id, deleted)) = existing {
                    if deleted.is_none() {
                        return Err(KError::Conflict("频道地址已经登记".into()));
                    }
                    tx.execute("UPDATE channel_rooms SET deleted_at=NULL,name=?1,enabled=?2,state_json='{}',version=version+1,updated_at=?3 WHERE id=?4",params![f.name.trim(),f.enabled,now_ms(),id]).map_err(err)?;
                    new_id = id;
                } else {
                    tx.execute("INSERT INTO channel_rooms (channel_id,kind,external_id,sub_id,name,enabled,created_at,updated_at) VALUES (?1,?2,?3,?4,?5,?6,?7,?7)",params![f.channel_id,f.kind,f.external_id,f.sub_id,f.name.trim(),f.enabled,now_ms()]).map_err(err)?;
                    new_id = tx.last_insert_rowid();
                }
            }
            tx.commit().map_err(err)?;
        }
        self.room(new_id)
    }
    pub async fn check(&self, id: i64, takeover: bool) -> Result<Channel, KError> {
        let old = self.channel(id)?;
        if old.provider != "telegram" {
            return Err(bad("该管理接口仅支持Telegram"));
        }
        let token = self.token(id)?;
        let result = self
            .core
            .telegram_api
            .request(&token, "getWebhookInfo", json!({}), None)
            .await;
        let code = match result {
            Ok(v) => {
                if v.get("url")
                    .and_then(Value::as_str)
                    .is_some_and(|s| !s.is_empty())
                {
                    if takeover {
                        self.core
                            .telegram_api
                            .request(
                                &token,
                                "deleteWebhook",
                                json!({"drop_pending_updates":false}),
                                None,
                            )
                            .await
                            .map_err(api_error)?;
                        None
                    } else {
                        Some("webhook_conflict")
                    }
                } else {
                    None
                }
            }
            Err(e) => Some(e.code),
        };
        self.update_channel_state(id, |s| {
            s.health = if code.is_some() { "error" } else { "ready" }.into();
            s.error = code.map(str::to_string);
            if takeover {
                s.receiver_owner = None;
                s.receiver_until = 0;
                s.generation += 1;
            }
        })?;
        let current = self.channel(id)?;
        if current.external_bot_id != old.external_bot_id {
            return Err(KError::Conflict("Bot changed".into()));
        }
        Ok(current)
    }
    pub async fn verify_room(&self, id: i64) -> Result<Room, KError> {
        let result = self.verify_room_inner(id).await;
        if result.is_err() {
            self.update_room_state(id, |state| {
                state.verified = false;
                state.health = "blocked".into();
                state.error = Some("verification_failed".into());
            })?;
        }
        result
    }
    async fn verify_room_inner(&self, id: i64) -> Result<Room, KError> {
        let room = self.room(id)?;
        let channel = self.channel(room.channel_id)?;
        if channel.provider != "telegram" {
            return Err(bad("该管理接口仅支持Telegram"));
        }
        let token = self.token(channel.id)?;
        let chat = self
            .core
            .telegram_api
            .request(&token, "getChat", json!({"chat_id":room.external_id}), None)
            .await
            .map_err(api_error)?;
        if id_string(chat.get("id")).as_deref() != Some(&room.external_id) {
            return Err(bad("频道地址不匹配"));
        }
        let kind = chat.get("type").and_then(Value::as_str).unwrap_or_default();
        if (room.kind == "private" && kind != "private")
            || (room.kind == "channel" && kind != "channel")
            || (["group", "topic"].contains(&room.kind.as_str())
                && !["group", "supergroup"].contains(&kind))
        {
            return Err(bad("频道类型不匹配"));
        }
        if kind != "private" {
            let member = self
                .core
                .telegram_api
                .request(
                    &token,
                    "getChatMember",
                    json!({"chat_id":room.external_id,"user_id":channel.external_bot_id}),
                    None,
                )
                .await
                .map_err(api_error)?;
            let status = member
                .get("status")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let restricted_media = status == "restricted"
                && ["can_send_messages", "can_send_photos", "can_send_documents"]
                    .iter()
                    .any(|key| member.get(*key).and_then(Value::as_bool) != Some(true));
            let group_media_disabled = ["group", "supergroup"].contains(&kind)
                && status == "member"
                && ["can_send_messages", "can_send_photos", "can_send_documents"]
                    .iter()
                    .any(|key| {
                        chat.get("permissions")
                            .and_then(|p| p.get(*key))
                            .and_then(Value::as_bool)
                            == Some(false)
                    });
            if ["left", "kicked"].contains(&status)
                || restricted_media
                || group_media_disabled
                || (kind == "channel"
                    && !(status == "creator"
                        || (status == "administrator"
                            && member.get("can_post_messages").and_then(Value::as_bool)
                                == Some(true))))
            {
                return Err(bad("Bot没有频道发送权限"));
            }
        }
        self.update_room_state(id, |s| {
            s.verified = room.kind != "topic";
            s.health = if s.verified {
                "verified"
            } else {
                "topic_unverified"
            }
            .into();
            s.error = None;
        })?;
        self.room(id)
    }
}
