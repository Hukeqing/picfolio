//! Upgrade only crawler-owned periodic jobs; preserve queue, files and one-off jobs.
use rusqlite::{Connection, Result, params};
use serde_json::{Value, json};
pub fn migrate(tx: &Connection, now: i64) -> Result<()> {
    let mut statement=tx.prepare("SELECT id,kind,paused,scheduled_at,checkpoint FROM jobs WHERE trigger_type='periodic' AND kind IN ('subscription_scan','pixiv_artist_scan','fetch_intake')")?;
    let old = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, Option<i64>>(3)?,
                r.get::<_, String>(4)?,
            ))
        })?
        .collect::<Result<Vec<_>>>()?;
    drop(statement);
    let mut paused = false;
    let mut download = now;
    let mut backoff = serde_json::Map::new();
    for (_, kind, pause, at, raw) in &old {
        let state: Value = serde_json::from_str(raw).map_err(|_| rusqlite::Error::InvalidQuery)?;
        if !state.is_object() {
            return Err(rusqlite::Error::InvalidQuery);
        }
        if kind == "fetch_intake" {
            paused |= *pause;
            download = download.max(at.unwrap_or(now));
        }
        if let Some(at) = state
            .get("retry_at")
            .and_then(Value::as_i64)
            .or_else(|| state.pointer("/platform/retry_at").and_then(Value::as_i64))
        {
            let previous = backoff
                .get("pixiv")
                .and_then(|v: &Value| v["retry_at"].as_i64())
                .unwrap_or(0);
            backoff.insert(
                "pixiv".into(),
                json!({"retry_at":at.max(previous),"error_code":"legacy_backoff"}),
            );
        }
    }
    let cp = json!({"v":1,"next_discovery_batch_at":now,"next_download_at":download,"provider_backoff":backoff});
    tx.execute("INSERT INTO jobs(id,kind,status,trigger_type,payload,checkpoint,scheduled_at,paused,created_at) VALUES('periodic-crawler-0','crawler','queued','periodic','{\"v\":1}',?1,?2,?3,?2)",params![cp.to_string(),now,paused])?;
    for (id, _, _, _, _) in old {
        tx.execute(
            "UPDATE intakes SET origin_job_id='periodic-crawler-0' WHERE origin_job_id=?1",
            [&id],
        )?;
        // Parent references are historical links, not execution dependencies.
        tx.execute(
            "UPDATE jobs SET parent_job_id='periodic-crawler-0' WHERE parent_job_id=?1",
            [&id],
        )?;
        tx.execute("DELETE FROM jobs WHERE id=?1", [&id])?;
    }
    tx.execute_batch("DROP TABLE subscription_intakes; DROP TABLE subscriptions;")
}
