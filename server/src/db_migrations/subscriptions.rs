// Frozen v19 DTOs and identity rules; no runtime subscription dependency.
const LEGACY_SCAN_JOB: &str = "periodic-pixiv-scan-0";
#[derive(serde::Serialize, serde::Deserialize)]
struct InitialImport {
    mode: String,
    limit: usize,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct SourceConfig {
    v: u32,
    initial_import: Option<InitialImport>,
}
impl SourceConfig {
    fn latest(limit: usize) -> Self {
        Self {
            v: 1,
            initial_import: Some(InitialImport {
                mode: "latest".into(),
                limit,
            }),
        }
    }
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ScanStatus {
    attempt_at: Option<i64>,
    success_at: Option<i64>,
    failure_count: u32,
    discovered_count: usize,
    error: Option<String>,
}
#[derive(Default, serde::Serialize, serde::Deserialize)]
struct ProfileStatus {
    avatar_hash: Option<String>,
    avatar_source_hash: Option<String>,
    avatar_error: Option<String>,
    attempt_at: Option<i64>,
    success_at: Option<i64>,
    error: Option<String>,
}
#[derive(serde::Serialize, serde::Deserialize)]
struct SubscriptionState {
    v: u32,
    initial_scan_complete: bool,
    platform: Value,
    scan: ScanStatus,
    profile: ProfileStatus,
    manual_scan_requested: bool,
}
impl Default for SubscriptionState {
    fn default() -> Self {
        Self {
            v: 1,
            initial_scan_complete: false,
            platform: json!({}),
            scan: ScanStatus::default(),
            profile: ProfileStatus::default(),
            manual_scan_requested: false,
        }
    }
}
struct Subject {
    external_id: String,
}
fn resolve_subject(raw: &str) -> Result<Subject, rusqlite::Error> {
    let input = raw.trim();
    let raw = if input.starts_with("https://") {
        let tail = input
            .strip_prefix("https://www.pixiv.net/users/")
            .or_else(|| input.strip_prefix("https://www.pixiv.net/en/users/"))
            .ok_or_else(invalid)?;
        tail.split(['/', '?', '#']).next().unwrap_or("")
    } else {
        input
    };
    if !raw.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    let id = raw.trim_start_matches('0');
    if id.is_empty() || id.len() > 20 || !id.bytes().all(|b| b.is_ascii_digit()) {
        return Err(invalid());
    }
    Ok(Subject {
        external_id: id.into(),
    })
}
use rusqlite::{Connection, OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashSet};
#[derive(Deserialize)]
struct Watch {
    owner_user_id: i32,
    artist_id: String,
    enabled: bool,
    backfill_count: Option<usize>,
}
#[derive(Deserialize)]
struct Payload {
    v: u32,
    watches: Vec<Watch>,
}
#[derive(Default, Deserialize)]
struct OldState {
    #[serde(default)]
    display_name: Option<String>,
    last_scan_attempt_at: Option<i64>,
    last_successful_scan_at: Option<i64>,
    next_scan_at: i64,
    failure_count: u32,
    last_discovered_count: usize,
    error: Option<String>,
    #[serde(default)]
    initial_scan_complete: bool,
}
#[derive(Deserialize)]
struct Checkpoint {
    v: u32,
    scans: BTreeMap<String, OldState>,
}
fn invalid() -> rusqlite::Error {
    rusqlite::Error::InvalidParameterName(
        "Invalid legacy subscription data; migration rolled back".into(),
    )
}
pub fn migrate(conn: &Connection, now: i64) -> rusqlite::Result<()> {
    let job: Option<(String, Option<String>, i64)> = conn
        .query_row(
            "SELECT payload,checkpoint,created_at FROM jobs WHERE id=?1",
            [LEGACY_SCAN_JOB],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?;
    let Some((payload, checkpoint, job_created)) = job else {
        return Ok(());
    };
    let checkpoint = checkpoint.unwrap_or_else(|| "{}".into());
    let payload: Payload = serde_json::from_str(&payload).map_err(|_| invalid())?;
    let checkpoint: Checkpoint = if checkpoint == "{}" {
        Checkpoint {
            v: 1,
            scans: BTreeMap::new(),
        }
    } else {
        serde_json::from_str(&checkpoint).map_err(|_| invalid())?
    };
    if payload.v != 1 || checkpoint.v != 1 || payload.watches.len() > 2000 {
        return Err(invalid());
    }
    let mut seen = HashSet::new();
    let mut rows = Vec::new();
    for watch in payload.watches {
        let owner_exists: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM users WHERE id=?1)",
            [watch.owner_user_id],
            |r| r.get(0),
        )?;
        if !owner_exists {
            return Err(invalid());
        }
        let subject = resolve_subject(&watch.artist_id).map_err(|_| invalid())?;
        if !seen.insert((watch.owner_user_id, subject.external_id.clone()))
            || watch.backfill_count.is_some_and(|n| n > 1000)
        {
            return Err(invalid());
        }
        let old = checkpoint
            .scans
            .get(&format!("{}:{}", watch.owner_user_id, watch.artist_id));
        let oldest:Option<i64>=conn.query_row("SELECT MIN(created_at) FROM intakes WHERE owner_user_id=?1 AND provider='pixiv' AND origin_job_id=?2 AND origin_key=?3",params![watch.owner_user_id,LEGACY_SCAN_JOB,watch.artist_id],|r|r.get(0))?;
        let created = oldest
            .or(old.and_then(|s| s.last_scan_attempt_at))
            .unwrap_or(job_created)
            .min(now);
        rows.push((created, watch, subject, old));
    }
    let orphan_count = checkpoint
        .scans
        .len()
        .saturating_sub(rows.iter().filter(|row| row.3.is_some()).count());
    log::info!(
        "subscription migration imported={} orphan_states={} creation_times=estimated",
        rows.len(),
        orphan_count
    );
    rows.sort_by(|a, b| {
        a.0.cmp(&b.0).then_with(|| {
            (a.1.owner_user_id, &a.2.external_id).cmp(&(b.1.owner_user_id, &b.2.external_id))
        })
    });
    for (created, watch, subject, old) in rows {
        let config = SourceConfig {
            v: 1,
            initial_import: watch
                .backfill_count
                .map(|n| SourceConfig::latest(n).initial_import.unwrap()),
        };
        let mut state = SubscriptionState::default();
        if let Some(old) = old {
            state.initial_scan_complete = old.initial_scan_complete;
            state.scan = ScanStatus {
                attempt_at: old.last_scan_attempt_at,
                success_at: old.last_successful_scan_at,
                failure_count: old.failure_count,
                discovered_count: old.last_discovered_count,
                error: old.error.clone(),
            };
        }
        conn.execute("INSERT INTO subscriptions (owner_user_id,provider,subject_type,external_id,display_name,enabled,config_json,state_json,next_scan_at,created_at,updated_at) VALUES (?1,'pixiv','author',?2,?3,?4,?5,?6,?7,?8,?9)",params![watch.owner_user_id,subject.external_id,old.and_then(|s|s.display_name.clone()),watch.enabled,serde_json::to_string(&config).map_err(|_|invalid())?,serde_json::to_string(&state).map_err(|_|invalid())?,watch.backfill_count.map(|_|old.map_or(0,|s|s.next_scan_at)),created,now])?;
        let id = conn.last_insert_rowid();
        conn.execute("INSERT INTO subscription_intakes (subscription_id,intake_id) SELECT ?1,id FROM intakes WHERE owner_user_id=?2 AND provider='pixiv' AND origin_job_id=?3 AND origin_key=?4",params![id,watch.owner_user_id,LEGACY_SCAN_JOB,watch.artist_id])?;
    }
    let checkpoint: Value = json!({"v":1});
    conn.execute(
        "UPDATE jobs SET kind='subscription_scan',payload=?1,checkpoint=?2 WHERE id=?3",
        params![
            json!({"v":1,"provider":"pixiv"}).to_string(),
            checkpoint.to_string(),
            LEGACY_SCAN_JOB
        ],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{db, test_support::TestDatabase};
    fn old_database(payload: Value, checkpoint: Value) -> (TestDatabase, String) {
        let db = TestDatabase::new();
        let conn = db.pool.get().unwrap();
        let path = conn.path().unwrap().to_owned();
        conn.execute_batch("DROP TABLE IF EXISTS subscription_intakes; DROP TABLE IF EXISTS subscriptions; DELETE FROM schema_migrations WHERE version=19;").unwrap();
        conn.execute("INSERT INTO jobs(id,kind,status,trigger_type,payload,checkpoint,paused,scheduled_at,created_at) VALUES(?1,'pixiv_artist_scan','queued','periodic',?2,?3,1,77,5)",params![LEGACY_SCAN_JOB,payload.to_string(),checkpoint.to_string()]).unwrap();
        drop(conn);
        (db, path)
    }
    fn state(next: i64) -> Value {
        json!({"display_name":"Old name","last_scan_attempt_at":40,"last_successful_scan_at":30,"next_scan_at":next,"failure_count":2,"last_discovered_count":9,"error":"old error","initial_scan_complete":true})
    }
    #[test]
    fn migration_preserves_state_relations_pause_and_approximate_old_order() {
        let payload = json!({"v":1,"watches":[{"owner_user_id":1,"artist_id":"2","enabled":true,"backfill_count":3},{"owner_user_id":1,"artist_id":"9","enabled":false,"backfill_count":0}]});
        let (db, path) = old_database(
            payload,
            json!({"v":1,"scans":{"1:2":state(200),"1:9":state(300)}}),
        );
        let conn = db.pool.get().unwrap();
        for (key, artist, created) in [("work-new", "2", 20), ("work-old", "9", 10)] {
            conn.execute("INSERT INTO intakes(owner_user_id,provider,source_key,source_url,origin_job_id,origin_key,status,created_at,updated_at) VALUES(1,'pixiv',?1,'https://example.test',?2,?3,'queued',?4,?4)",params![key,LEGACY_SCAN_JOB,artist,created]).unwrap();
        }
        drop(conn);
        db::init_db(&path).unwrap();
        db::init_db(&path).unwrap();
        let conn = db.pool.get().unwrap();
        let mut stmt=conn.prepare("SELECT external_id,enabled,next_scan_at,state_json,created_at FROM subscriptions ORDER BY created_at,id").unwrap();
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, bool>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, i64>(4)?,
                ))
            })
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].0, "9");
        assert!(!rows[0].1);
        assert_eq!(rows[0].2, 300);
        assert_eq!(rows[0].4, 10);
        let saved: SubscriptionState = serde_json::from_str(&rows[0].3).unwrap();
        assert!(saved.initial_scan_complete);
        assert_eq!(saved.scan.failure_count, 2);
        assert_eq!(saved.scan.success_at, Some(30));
        assert!(saved.profile.attempt_at.is_none());
        let job: (String, bool, i64) = conn
            .query_row(
                "SELECT kind,paused,scheduled_at FROM jobs WHERE id=?1",
                [LEGACY_SCAN_JOB],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(job, ("subscription_scan".into(), true, 77));
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM subscription_intakes", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            2
        );
        assert_eq!(
            conn.prepare("PRAGMA table_info(subscriptions)")
                .unwrap()
                .query_map([], |r| r.get::<_, String>(1))
                .unwrap()
                .count(),
            13
        );
    }
    #[test]
    fn missing_checkpoint_and_legacy_config_are_not_silently_scheduled() {
        let (db, path) = old_database(
            json!({"v":1,"watches":[{"owner_user_id":1,"artist_id":"00075","enabled":true,"start_at":1}]}),
            json!({}),
        );
        db::init_db(&path).unwrap();
        let conn = db.pool.get().unwrap();
        let row: (String, Option<i64>, String) = conn
            .query_row(
                "SELECT external_id,next_scan_at,state_json FROM subscriptions",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row.0, "75");
        assert_eq!(row.1, None);
        let state: SubscriptionState = serde_json::from_str(&row.2).unwrap();
        assert!(!state.initial_scan_complete);
    }
    #[test]
    fn thousand_legacy_subscriptions_migrate_without_growing_job_json() {
        let watches:Vec<_>=(1..=1000).map(|id|json!({"owner_user_id":1,"artist_id":id.to_string(),"enabled":true,"backfill_count":0})).collect();
        let (db, path) = old_database(json!({"v":1,"watches":watches}), json!({}));
        crate::db::init_db(&path).unwrap();
        let conn = db.pool.get().unwrap();
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM subscriptions", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1000
        );
        let bytes: i64 = conn
            .query_row(
                "SELECT length(payload)+length(checkpoint) FROM jobs WHERE id=?1",
                [LEGACY_SCAN_JOB],
                |r| r.get(0),
            )
            .unwrap();
        assert!(bytes < 100);
    }

    #[test]
    fn invalid_and_duplicate_legacy_data_roll_back_schema_and_job() {
        for payload in [
            json!({"v":99,"watches":[]}),
            json!({"v":1,"watches":[{"owner_user_id":99,"artist_id":"7","enabled":true,"backfill_count":2}]}),
            json!({"v":1,"watches":[{"owner_user_id":1,"artist_id":"07","enabled":true,"backfill_count":2},{"owner_user_id":1,"artist_id":"7","enabled":true,"backfill_count":2}]}),
        ] {
            let (db, path) = old_database(payload, json!({}));
            assert!(db::init_db(&path).is_err());
            let conn = db.pool.get().unwrap();
            assert_eq!(
                conn.query_row(
                    "SELECT COUNT(*) FROM sqlite_master WHERE name='subscriptions'",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
            assert_eq!(
                conn.query_row(
                    "SELECT COUNT(*) FROM schema_migrations WHERE version=19",
                    [],
                    |r| r.get::<_, i64>(0)
                )
                .unwrap(),
                0
            );
            assert_eq!(
                conn.query_row(
                    "SELECT kind FROM jobs WHERE id=?1",
                    [LEGACY_SCAN_JOB],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                "pixiv_artist_scan"
            );
        }
    }
}
