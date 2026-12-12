//! Durable chat-level pacing shared by topics, subscriptions and command replies.
use super::*;
use crate::common::env::TelegramPacingConfig;
pub(super) fn state(c: &Connection, channel: i64, chat: &str) -> Result<(i64, i64, i64), KError> {
    c.query_row("SELECT next_send_at,interval_ms,success_count FROM channel_chat_pacing WHERE channel_id=?1 AND chat_id=?2", params![channel, chat], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).optional().map_err(err).map(|v| v.unwrap_or((0, 0, 0)))
}
pub(super) fn reserve(
    c: &Connection,
    channel: i64,
    chat: &str,
    now: i64,
    count: usize,
    cfg: &TelegramPacingConfig,
) -> Result<i64, KError> {
    let (next, interval, _) = state(c, channel, chat)?;
    if next > now {
        return Ok(next);
    }
    let interval = interval.max(cfg.chat_interval_ms as i64);
    let until = now.saturating_add(interval.saturating_mul(count.max(1) as i64));
    c.execute("INSERT INTO channel_chat_pacing(channel_id,chat_id,next_send_at,interval_ms,success_count,updated_at) VALUES (?1,?2,?3,?4,0,?5) ON CONFLICT(channel_id,chat_id) DO UPDATE SET next_send_at=?3,interval_ms=?4,updated_at=?5",params![channel,chat,until,interval,now]).map_err(err)?;
    Ok(now)
}
pub(super) fn rate_limited(
    c: &Connection,
    channel: i64,
    chat: &str,
    until: i64,
    now: i64,
    cfg: &TelegramPacingConfig,
) -> Result<(), KError> {
    let (next, interval, _) = state(c, channel, chat)?;
    let interval = interval
        .max(cfg.chat_interval_ms as i64)
        .saturating_mul(2)
        .min(cfg.max_chat_interval_ms as i64);
    c.execute("INSERT INTO channel_chat_pacing(channel_id,chat_id,next_send_at,interval_ms,success_count,updated_at) VALUES (?1,?2,?3,?4,0,?5) ON CONFLICT(channel_id,chat_id) DO UPDATE SET next_send_at=?3,interval_ms=?4,success_count=0,updated_at=?5",params![channel,chat,next.max(until),interval,now]).map_err(err)?;
    Ok(())
}
pub(super) fn failure(c: &Connection, channel: i64, chat: &str) -> Result<(), KError> {
    c.execute(
        "UPDATE channel_chat_pacing SET success_count=0 WHERE channel_id=?1 AND chat_id=?2",
        params![channel, chat],
    )
    .map_err(err)?;
    Ok(())
}
pub(super) fn success(
    c: &Connection,
    channel: i64,
    chat: &str,
    now: i64,
    cfg: &TelegramPacingConfig,
) -> Result<(), KError> {
    let (_, interval, successes) = state(c, channel, chat)?;
    let count = successes + 1;
    let (interval, count) = if count >= cfg.recovery_successes as i64 {
        ((interval * 3 / 4).max(cfg.chat_interval_ms as i64), 0)
    } else {
        (interval.max(cfg.chat_interval_ms as i64), count)
    };
    c.execute("UPDATE channel_chat_pacing SET interval_ms=?3,success_count=?4,updated_at=?5 WHERE channel_id=?1 AND chat_id=?2",params![channel,chat,interval,count,now]).map_err(err)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;

    #[test]
    fn chat_budget_counts_album_items_and_survives_new_connections() {
        let db = TestDatabase::new();
        let c = db.pool.get().unwrap();
        c.execute("INSERT INTO message_channels(id,provider,external_bot_id,name,owner_user_id,encrypted_credentials,created_at,updated_at) VALUES (1,'telegram','1','bot',1,'x',0,0)", []).unwrap();
        let cfg = TelegramPacingConfig::default();
        assert_eq!(reserve(&c, 1, "-100", 1000, 5, &cfg).unwrap(), 1000);
        assert_eq!(state(&c, 1, "-100").unwrap().0, 21000);
        drop(c);
        let c = db.pool.get().unwrap();
        assert_eq!(reserve(&c, 1, "-100", 2000, 1, &cfg).unwrap(), 21000);
        assert_eq!(reserve(&c, 1, "-101", 2000, 1, &cfg).unwrap(), 2000);
    }

    #[test]
    fn flood_wait_increases_interval_and_successes_recover_gradually() {
        let db = TestDatabase::new();
        let c = db.pool.get().unwrap();
        c.execute("INSERT INTO message_channels(id,provider,external_bot_id,name,owner_user_id,encrypted_credentials,created_at,updated_at) VALUES (1,'telegram','1','bot',1,'x',0,0)", []).unwrap();
        let cfg = TelegramPacingConfig {
            recovery_successes: 2,
            ..Default::default()
        };
        reserve(&c, 1, "-100", 1000, 1, &cfg).unwrap();
        rate_limited(&c, 1, "-100", 32000, 1000, &cfg).unwrap();
        assert_eq!(state(&c, 1, "-100").unwrap(), (32000, 8000, 0));
        rate_limited(&c, 1, "-100", 35000, 2000, &cfg).unwrap();
        assert_eq!(state(&c, 1, "-100").unwrap(), (35000, 16000, 0));
        success(&c, 1, "-100", 36000, &cfg).unwrap();
        assert_eq!(state(&c, 1, "-100").unwrap().1, 16000);
        success(&c, 1, "-100", 37000, &cfg).unwrap();
        assert_eq!(state(&c, 1, "-100").unwrap().1, 12000);
    }
    #[test]
    fn migration_preserves_largest_topic_cooldown_and_active_distribution() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE message_channels(id INTEGER PRIMARY KEY); CREATE TABLE channel_rooms(channel_id INTEGER,external_id TEXT,state_json TEXT); CREATE TABLE internal_events(kind TEXT,status TEXT,expires_at INTEGER,payload_json TEXT); INSERT INTO message_channels VALUES(1); INSERT INTO channel_rooms VALUES(1,'-100','{\"cooldown_until\":123}'),(1,'-100','{\"cooldown_until\":456}'); INSERT INTO internal_events VALUES('channel_send_requested','retrying',100,'{\"ChannelSendRequested\":{\"purpose\":\"distribution\"}}'),('channel_send_requested','retrying',200,'{\"ChannelSendRequested\":{\"purpose\":\"reply\"}}');").unwrap();
        c.execute_batch(include_str!(
            "../../migrations/0027_channel_chat_pacing.sql"
        ))
        .unwrap();
        assert_eq!(state(&c, 1, "-100").unwrap().0, 456);
        let expiries: Vec<Option<i64>> = c
            .prepare("SELECT expires_at FROM internal_events ORDER BY rowid")
            .unwrap()
            .query_map([], |row| row.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(expiries, vec![None, Some(200)]);
    }
    #[test]
    fn job_config_migration_preserves_existing_values_and_custom_pacing() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch("CREATE TABLE jobs(kind TEXT,execution_config TEXT); INSERT INTO jobs VALUES('dispatch_events','{\"batch_size\":11,\"max_batch_seconds\":9}'),('dispatch_events','{\"batch_size\":15,\"telegram_pacing\":{\"chat_interval_ms\":9000}}'),('crawler','{\"batch_size\":5}');").unwrap();
        c.execute_batch(include_str!(
            "../../migrations/0028_dispatch_telegram_pacing.sql"
        ))
        .unwrap();
        let values: Vec<serde_json::Value> = c
            .prepare("SELECT execution_config FROM jobs ORDER BY rowid")
            .unwrap()
            .query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(|v| serde_json::from_str(&v.unwrap()).unwrap())
            .collect();
        assert_eq!(values[0]["batch_size"], 11);
        assert_eq!(values[0]["max_batch_seconds"], 9);
        assert_eq!(values[0]["telegram_pacing"]["chat_interval_ms"], 4000);
        assert_eq!(values[1]["telegram_pacing"]["chat_interval_ms"], 9000);
        assert!(values[2].get("telegram_pacing").is_none());
    }
}
