use rusqlite::{Connection, Result, params};
use serde_json::{Value, json};
use std::collections::BTreeMap;

// Merge all old snapshot cursors conservatively: every item after the smallest
// cursor is checked again, while failures and pause state are retained.
pub fn migrate(tx: &Connection) -> Result<()> {
    let mut stmt = tx.prepare("SELECT id, checkpoint, paused, scheduled_at, payload FROM jobs WHERE kind='generate_missing_snapshots' AND id LIKE 'periodic-snapshot-%' AND status != 'cancelled' ORDER BY id")?;
    let rows = stmt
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
    drop(stmt);
    if rows.is_empty() {
        tx.execute("DELETE FROM jobs WHERE kind='generate_missing_snapshots' AND id LIKE 'periodic-snapshot-%'", [])?;
        return Ok(());
    }
    let mut cursor = i64::MAX;
    let mut failures = BTreeMap::new();
    for (_, raw, _, _, _) in &rows {
        let value: Value = serde_json::from_str(raw).unwrap_or_default();
        cursor = cursor.min(
            value
                .get("last_item_id")
                .and_then(Value::as_i64)
                .unwrap_or(0),
        );
        if let Some(items) = value.get("failures").and_then(Value::as_array) {
            for item in items {
                if let Some(id) = item.get("item_id").and_then(Value::as_i64) {
                    failures.insert(id, item.clone());
                }
            }
        }
    }
    // A missing active shard means its progress is unknown; restart from zero.
    let expected = rows
        .iter()
        .filter_map(|r| {
            serde_json::from_str::<Value>(&r.4)
                .ok()?
                .get("shard_count")?
                .as_u64()
        })
        .max()
        .unwrap_or(1) as usize;
    if rows.len() < expected {
        cursor = 0;
    }
    let target = "periodic-snapshot-0";
    let exists: bool = tx.query_row(
        "SELECT EXISTS(SELECT 1 FROM jobs WHERE id=?1)",
        [target],
        |r| r.get(0),
    )?;
    if !exists {
        let now = chrono::Utc::now().timestamp();
        tx.execute("INSERT INTO jobs(id,kind,status,trigger_type,created_at) VALUES(?1,'generate_missing_snapshots','queued','periodic',?2)", params![target, now])?;
    }
    let paused = rows.iter().any(|r| r.2);
    let scheduled = rows.iter().filter_map(|r| r.3).min();
    let checkpoint =
        json!({"last_item_id":cursor, "failures":failures.into_values().collect::<Vec<_>>()});
    tx.execute("UPDATE jobs SET payload='{}', checkpoint=?1, paused=?2, scheduled_at=?3, status='queued', worker_id=NULL, heartbeat_at=NULL, error=NULL WHERE id=?4", params![checkpoint.to_string(),paused,scheduled,target])?;
    tx.execute("UPDATE jobs SET parent_job_id=?1 WHERE parent_job_id IN (SELECT id FROM jobs WHERE kind='generate_missing_snapshots' AND id LIKE 'periodic-snapshot-%' AND id<>?1)", [target])?;
    tx.execute("UPDATE intakes SET origin_job_id=?1 WHERE origin_job_id IN (SELECT id FROM jobs WHERE kind='generate_missing_snapshots' AND id LIKE 'periodic-snapshot-%' AND id<>?1)", [target])?;
    tx.execute("DELETE FROM jobs WHERE kind='generate_missing_snapshots' AND id LIKE 'periodic-snapshot-%' AND id<>?1", [target])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;

    #[test]
    fn merges_snapshot_shards_without_skipping_and_keeps_pause_and_failures() {
        let db = TestDatabase::new();
        let conn = db.pool.get().unwrap();
        conn.execute("INSERT INTO jobs(id,kind,status,trigger_type,payload,checkpoint,paused,created_at) VALUES('periodic-snapshot-0','generate_missing_snapshots','queued','periodic',?1,?2,0,1)", params![json!({"shard_count":2}).to_string(), json!({"last_item_id": 100, "failures":[{"item_id":55,"attempts":2}]}).to_string()]).unwrap();
        conn.execute("INSERT INTO jobs(id,kind,status,trigger_type,payload,checkpoint,paused,created_at) VALUES('periodic-snapshot-1','generate_missing_snapshots','queued','periodic',?1,?2,1,1)", params![json!({"shard_count":2}).to_string(), json!({"last_item_id": 200}).to_string()]).unwrap();
        migrate(&conn).unwrap();
        let (checkpoint, paused): (String, bool) = conn
            .query_row(
                "SELECT checkpoint,paused FROM jobs WHERE id='periodic-snapshot-0'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let checkpoint: Value = serde_json::from_str(&checkpoint).unwrap();
        assert_eq!(checkpoint["last_item_id"], 100);
        assert_eq!(checkpoint["failures"][0]["item_id"], 55);
        assert!(paused);
        let count: i64 = conn
            .query_row(
                "SELECT count(*) FROM jobs WHERE kind='generate_missing_snapshots'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 1);
    }
}
