#[path = "db_migrations/following.rs"]
mod following_migration;
#[path = "db_migrations/job_execution.rs"]
mod job_execution_migration;
#[path = "db_migrations/subscriptions.rs"]
mod subscription_migration;
pub mod timing;
use r2d2::{ManageConnection, Pool};
use rusqlite::{Connection, OptionalExtension, Result, params};
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

pub struct SqliteManager {
    path: String,
}

struct Migration {
    version: i64,
    name: &'static str,
    sql: &'static str,
}

const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "initial",
        sql: include_str!("../migrations/0001_initial.sql"),
    },
    Migration {
        version: 2,
        name: "items_created_at_index",
        sql: include_str!("../migrations/0002_items_created_at_index.sql"),
    },
    Migration {
        version: 3,
        name: "item_tag_indexes",
        sql: include_str!("../migrations/0003_item_tag_indexes.sql"),
    },
    Migration {
        version: 4,
        name: "items_diff_cover",
        sql: include_str!("../migrations/0004_items_diff_cover.sql"),
    },
    Migration {
        version: 5,
        name: "job_schema",
        sql: include_str!("../migrations/0005_job_schema.sql"),
    },
    Migration {
        version: 6,
        name: "user_session_tokens",
        sql: include_str!("../migrations/0006_user_session_tokens.sql"),
    },
    Migration {
        version: 7,
        name: "browser_bridge",
        sql: include_str!("../migrations/0007_browser_bridge.sql"),
    },
    Migration {
        version: 8,
        name: "drop_browser_pairings",
        sql: include_str!("../migrations/0008_drop_browser_pairings.sql"),
    },
    Migration {
        version: 9,
        name: "intakes",
        sql: include_str!("../migrations/0009_intakes.sql"),
    },
    Migration {
        version: 10,
        name: "intake_origin_device",
        sql: include_str!("../migrations/0010_intake_origin_device.sql"),
    },
    Migration {
        version: 11,
        name: "items_soft_delete",
        sql: include_str!("../migrations/0011_items_soft_delete.sql"),
    },
    Migration {
        version: 12,
        name: "pixiv_credentials",
        sql: include_str!("../migrations/0012_pixiv_credentials.sql"),
    },
    Migration {
        version: 13,
        name: "rebuild_intakes",
        sql: include_str!("../migrations/0013_rebuild_intakes.sql"),
    },
    Migration {
        version: 14,
        name: "hide_before_start_intakes",
        sql: include_str!("../migrations/0014_hide_before_start_intakes.sql"),
    },
    Migration {
        version: 15,
        name: "tag_aliases",
        sql: include_str!("../migrations/0015_tag_aliases.sql"),
    },
    Migration {
        version: 16,
        name: "job_pause",
        sql: include_str!("../migrations/0016_job_pause.sql"),
    },
    Migration {
        version: 17,
        name: "intake_fetched_at",
        sql: include_str!("../migrations/0017_intake_fetched_at.sql"),
    },
    Migration {
        version: 18,
        name: "tag_merge_target",
        sql: include_str!("../migrations/0018_tag_merge_target.sql"),
    },
    Migration {
        version: 19,
        name: "subscriptions",
        sql: include_str!("../migrations/0019_subscriptions.sql"),
    },
    Migration {
        version: 20,
        name: "external_credentials",
        sql: include_str!("../migrations/0020_external_credentials.sql"),
    },
    Migration {
        version: 21,
        name: "credential_fields",
        sql: include_str!("../migrations/0021_credential_fields.sql"),
    },
    Migration {
        version: 22,
        name: "following_crawler",
        sql: include_str!("../migrations/0022_following_crawler.sql"),
    },
    Migration {
        version: 23,
        name: "job_execution_config",
        sql: include_str!("../migrations/0023_job_execution_config.sql"),
    },
    Migration {
        version: 24,
        name: "internal_events",
        sql: include_str!("../migrations/0024_internal_events.sql"),
    },
    Migration {
        version: 25,
        name: "channels",
        sql: include_str!("../migrations/0025_channels.sql"),
    },
    Migration {
        version: 26,
        name: "hide_channel_event_history",
        sql: include_str!("../migrations/0026_hide_channel_event_history.sql"),
    },
    Migration {
        version: 27,
        name: "channel_chat_pacing",
        sql: include_str!("../migrations/0027_channel_chat_pacing.sql"),
    },
    Migration {
        version: 28,
        name: "dispatch_telegram_pacing",
        sql: include_str!("../migrations/0028_dispatch_telegram_pacing.sql"),
    },
    Migration {
        version: 29,
        name: "tag_cover",
        sql: include_str!("../migrations/0029_tag_cover.sql"),
    },
    Migration {
        version: 30,
        name: "item_added_at",
        sql: include_str!("../migrations/0030_item_added_at.sql"),
    },
    Migration {
        version: 31,
        name: "item_file_path_index",
        sql: include_str!("../migrations/0031_item_file_path_index.sql"),
    },
    Migration {
        version: 32,
        name: "diff_position",
        sql: include_str!("../migrations/0032_diff_position.sql"),
    },
    Migration {
        version: 33,
        name: "similarity",
        sql: include_str!("../migrations/0033_similarity.sql"),
    },
    Migration {
        version: 34,
        name: "similarity_scope",
        sql: include_str!("../migrations/0034_similarity_scope.sql"),
    },
    Migration {
        version: 35,
        name: "similarity_snapshots",
        sql: include_str!("../migrations/0035_similarity_snapshots.sql"),
    },
    Migration {
        version: 36,
        name: "similarity_retries",
        sql: include_str!("../migrations/0036_similarity_retries.sql"),
    },
];

impl SqliteManager {
    pub fn new(path: impl AsRef<Path>) -> Self {
        Self {
            path: path.as_ref().to_string_lossy().to_string(),
        }
    }
}

impl ManageConnection for SqliteManager {
    type Connection = Connection;
    type Error = rusqlite::Error;

    fn connect(&self) -> Result<Connection> {
        let conn = Connection::open(&self.path)?;
        conn.execute_batch("PRAGMA foreign_keys = ON; PRAGMA busy_timeout = 5000;")?;
        timing::install(&conn);
        Ok(conn)
    }

    fn is_valid(&self, conn: &mut Connection) -> Result<()> {
        conn.query_row("SELECT 1", [], |_row| Ok(()))?;
        Ok(())
    }

    fn has_broken(&self, _conn: &mut Connection) -> bool {
        false
    }
}

pub type DbPool = Pool<SqliteManager>;

pub fn init_db(path: &str) -> Result<Option<String>> {
    let mut conn = Connection::open(path)?;
    conn.execute_batch(
        "PRAGMA journal_mode = WAL; PRAGMA synchronous = NORMAL; PRAGMA busy_timeout = 5000;",
    )?;

    let previous_version = read_application_version(&conn)?;
    ensure_schema_migrations_table(&conn)?;
    adopt_legacy_schema(&mut conn)?;
    apply_migrations(&mut conn)?;

    // Include tables this startup connection has never queried, such as items.
    if let Err(error) = conn.execute_batch("PRAGMA optimize=0x10002;") {
        log::warn!("SQLite query statistics maintenance failed: {error}");
    }

    let current_version =
        option_env!("PICFOLIO_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    log::info!(
        "database schema initialized; application build version={}, previous build version={:?}",
        current_version,
        previous_version
    );
    conn.execute(
        "INSERT OR REPLACE INTO config (key, value) VALUES (?1, ?2)",
        params!["version", current_version],
    )?;
    Ok(previous_version)
}

fn read_application_version(conn: &Connection) -> Result<Option<String>> {
    if !table_exists(conn, "config")? {
        return Ok(None);
    }
    conn.query_row(
        "SELECT value FROM config WHERE key = 'version' LIMIT 1",
        [],
        |row| row.get(0),
    )
    .optional()
}

fn ensure_schema_migrations_table(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS schema_migrations (
            version INTEGER PRIMARY KEY,
            name TEXT NOT NULL,
            applied_at INTEGER NOT NULL
        );",
    )
}

// A pre-migration database is adopted once from its real schema. Build versions
// are deliberately not used to determine future migration state.
fn adopt_legacy_schema(conn: &mut Connection) -> Result<()> {
    let has_records: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations LIMIT 1)",
        [],
        |row| row.get(0),
    )?;
    if has_records || !table_exists(conn, "config")? {
        return Ok(());
    }

    let tx = conn.transaction()?;
    if table_exists(&tx, "items")? {
        record_migration(&tx, 1, "initial")?;
    }
    if index_exists(&tx, "idx_items_created_at_id")? {
        record_migration(&tx, 2, "items_created_at_index")?;
    }
    if index_exists(&tx, "idx_item_tags_tag_id_item_id")?
        && index_exists(&tx, "ux_item_tags_item_id_tag_id")?
    {
        record_migration(&tx, 3, "item_tag_indexes")?;
    }
    if column_exists(&tx, "items", "diff_cover_id")? {
        record_migration(&tx, 4, "items_diff_cover")?;
    }
    if column_exists(&tx, "config", "default_value")? && table_exists(&tx, "jobs")? {
        record_migration(&tx, 5, "job_schema")?;
    }
    tx.commit()
}

fn apply_migrations(conn: &mut Connection) -> Result<()> {
    // Both branches used 20 and 21; retain existing markers and bridge the missing schema.
    let event_branch: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=20 AND name='internal_events')",
        [], |row| row.get(0),
    )?;
    if event_branch && table_exists(conn, "pixiv_credentials")? {
        let tx = conn.transaction()?;
        tx.execute_batch(include_str!("../migrations/0020_external_credentials.sql"))?;
        tx.commit()?;
    }
    if event_branch
        && conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=21 AND name='channels')",
            [],
            |row| row.get::<_, bool>(0),
        )?
        && table_exists(conn, "external_credentials")?
        && column_exists(conn, "external_credentials", "credential_type")?
    {
        let tx = conn.transaction()?;
        tx.execute_batch(include_str!("../migrations/0021_credential_fields.sql"))?;
        tx.commit()?;
    }
    for migration in MIGRATIONS {
        let applied: bool = conn.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version = ?1)",
            [migration.version],
            |row| row.get(0),
        )?;
        if applied {
            continue;
        }
        log::info!(
            "applying database migration version={} name={}",
            migration.version,
            migration.name
        );
        let tx = conn.transaction()?;
        if migration.version != 25 || !table_exists(&tx, "message_channels")? {
            tx.execute_batch(migration.sql)?;
        }
        if migration.version == 19 {
            subscription_migration::migrate(&tx, current_timestamp())?;
        }
        if migration.version == 23 {
            job_execution_migration::migrate(&tx)?;
        }
        if migration.version == 22 {
            following_migration::migrate(&tx, current_timestamp())?;
        }
        record_migration(&tx, migration.version, migration.name)?;
        tx.commit()?;
    }
    Ok(())
}

fn record_migration(conn: &Connection, version: i64, name: &str) -> Result<()> {
    conn.execute(
        "INSERT OR IGNORE INTO schema_migrations (version, name, applied_at) VALUES (?1, ?2, ?3)",
        params![version, name, current_timestamp()],
    )?;
    Ok(())
}

fn table_exists(conn: &Connection, table: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?1)",
        [table],
        |row| row.get(0),
    )
}

fn index_exists(conn: &Connection, index: &str) -> Result<bool> {
    conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'index' AND name = ?1)",
        [index],
        |row| row.get(0),
    )
}

fn column_exists(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut statement = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    statement
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<Result<Vec<_>>>()
        .map(|columns| columns.iter().any(|name| name == column))
}

fn current_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::file_type::FileType;
    use crate::test_support::TestDatabase;
    use std::fs;
    use uuid::Uuid;

    #[test]
    fn diff_position_migration_recovers_complete_sources_and_preserves_ambiguous_groups() {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("CREATE TABLE items(id INTEGER PRIMARY KEY, diff_cover_id INTEGER, created_at INTEGER, deleted_at INTEGER);
            CREATE TABLE intakes(id INTEGER PRIMARY KEY,status TEXT,media_json TEXT,import_options_json TEXT);
            INSERT INTO items VALUES(1,1,0,NULL),(2,1,0,NULL),(3,1,0,NULL),
                (4,4,0,NULL),(5,4,0,NULL),(6,4,0,NULL),(7,NULL,0,NULL);").unwrap();
        for (i, ids) in [[1, 2, 3], [4, 5, 6], [4, 6, 5]].iter().enumerate() {
            let media:Vec<_> = ids.iter().enumerate().map(|(page,id)|serde_json::json!({"selected":true,"media_index":page,"item_id":id})).collect();
            conn.execute(
                "INSERT INTO intakes VALUES(?1,'imported',?2,?3)",
                rusqlite::params![
                    i,
                    serde_json::to_string(&media).unwrap(),
                    r#"{"group_mode":"diff"}"#
                ],
            )
            .unwrap();
        }
        conn.execute_batch(include_str!("../migrations/0032_diff_position.sql"))
            .unwrap();
        let rows = conn
            .prepare("SELECT diff_position FROM items ORDER BY id")
            .unwrap()
            .query_map([], |r| r.get::<_, Option<i64>>(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap();
        assert_eq!(
            rows,
            [Some(0), Some(1), Some(2), Some(0), Some(2), Some(1), None]
        );
    }

    #[test]
    fn divergent_event_migrations_preserve_events_and_credentials() {
        for channels_applied in [false, true] {
            let mut conn = Connection::open_in_memory().unwrap();
            ensure_schema_migrations_table(&conn).unwrap();
            for migration in &MIGRATIONS[..19] {
                conn.execute_batch(migration.sql).unwrap();
                record_migration(&conn, migration.version, migration.name).unwrap();
            }
            conn.execute(
                "INSERT INTO users(id,username,password_hash,role) VALUES(1,'admin','hash',5)",
                [],
            )
            .unwrap();
            conn.execute(
                "INSERT INTO pixiv_credentials VALUES(1,'kept-ciphertext',123)",
                [],
            )
            .unwrap();
            conn.execute_batch(include_str!("../migrations/0020_internal_events.sql"))
                .unwrap();
            record_migration(&conn, 20, "internal_events").unwrap();
            conn.execute("INSERT INTO internal_events (id,operation_id,kind,actor_id,payload_json,occurred_at,trigger_at,next_attempt_at,status,max_retries,consumers_json,created_at,updated_at) VALUES ('kept','op','item_tags_changed',1,'{}',1,2,2,'pending',3,'[]',1,1)", []).unwrap();
            if channels_applied {
                conn.execute_batch(include_str!("../migrations/0021_channels.sql"))
                    .unwrap();
                record_migration(&conn, 21, "channels").unwrap();
            }
            apply_migrations(&mut conn).unwrap();
            apply_migrations(&mut conn).unwrap();
            assert!(table_exists(&conn, "message_channels").unwrap());
            assert_eq!(
                conn.query_row("SELECT id FROM internal_events", [], |r| r
                    .get::<_, String>(0))
                    .unwrap(),
                "kept"
            );
            assert_eq!(
                conn.query_row(
                    "SELECT encrypted_secret FROM external_credentials",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                "legacy-cookie:kept-ciphertext"
            );
            assert_eq!(
                conn.query_row(
                    "SELECT name FROM schema_migrations WHERE version=20",
                    [],
                    |r| r.get::<_, String>(0)
                )
                .unwrap(),
                "internal_events"
            );
        }
    }

    #[test]
    fn credential_migration_failure_restores_old_table_and_does_not_record_version() {
        let mut conn = Connection::open_in_memory().unwrap();
        ensure_schema_migrations_table(&conn).unwrap();
        for migration in &MIGRATIONS[..19] {
            conn.execute_batch(migration.sql).unwrap();
            record_migration(&conn, migration.version, migration.name).unwrap();
        }
        conn.execute(
            "INSERT INTO users(id,username,password_hash,role) VALUES(1,'test-admin','test',5)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO pixiv_credentials VALUES(1,'test-preserved-ciphertext',123)",
            [],
        )
        .unwrap();
        // Fail after the copy and DROP, at the final migration marker write.
        conn.execute_batch("CREATE TRIGGER reject_credential_marker BEFORE INSERT ON schema_migrations WHEN NEW.version=20 BEGIN SELECT RAISE(ABORT,'test migration failure'); END;").unwrap();
        assert!(apply_migrations(&mut conn).is_err());
        assert!(table_exists(&conn, "pixiv_credentials").unwrap());
        assert!(!table_exists(&conn, "external_credentials").unwrap());
        assert_eq!(
            conn.query_row(
                "SELECT encrypted_session FROM pixiv_credentials WHERE owner_user_id=1",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "test-preserved-ciphertext"
        );
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM schema_migrations WHERE version=20",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
            0
        );
        conn.execute_batch("DROP TRIGGER reject_credential_marker;")
            .unwrap();
        apply_migrations(&mut conn).unwrap();
        assert!(!table_exists(&conn, "pixiv_credentials").unwrap());
        assert_eq!(
            conn.query_row(
                "SELECT encrypted_secret FROM external_credentials WHERE id='legacy-pixiv-1'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "legacy-cookie:test-preserved-ciphertext"
        );
    }

    #[test]
    fn fetched_time_migration_preserves_rows_and_backfills_only_pending() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..16] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.execute("INSERT INTO users (id, username, password_hash, role) VALUES (1, 'migration-test', 'test-only', 5)", []).unwrap();
        conn.execute_batch("INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, created_at, updated_at) VALUES (1, 'pixiv', 'a', 'a', 'staged', 1, 20), (1, 'pixiv', 'b', 'b', 'failed', 2, 30);").unwrap();
        conn.execute_batch(MIGRATIONS[16].sql).unwrap();
        let rows = conn
            .prepare("SELECT source_key, updated_at, fetched_at FROM intakes ORDER BY id")
            .unwrap()
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, Option<i64>>(2)?,
                ))
            })
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();
        assert_eq!(
            rows,
            vec![("a".into(), 20, Some(20)), ("b".into(), 30, None)]
        );
    }

    #[test]
    fn job_pause_migration_preserves_existing_job_state() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..15] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.execute("INSERT INTO jobs (id, kind, status, trigger_type, checkpoint, created_at) VALUES ('existing', 'fetch_intake', 'queued', 'periodic', '{}', 1)", []).unwrap();
        conn.execute_batch(MIGRATIONS[15].sql).unwrap();
        let row: (bool, String, String) = conn
            .query_row(
                "SELECT paused, status, checkpoint FROM jobs WHERE id = 'existing'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .unwrap();
        assert_eq!(row, (false, "queued".into(), "{}".into()));
        assert!(conn.execute("UPDATE jobs SET paused = 2", []).is_err());
    }

    #[test]
    fn alias_migration_preserves_existing_tags_and_bindings() {
        let conn = Connection::open_in_memory().unwrap();
        for migration in &MIGRATIONS[..14] {
            conn.execute_batch(migration.sql).unwrap();
        }
        conn.execute_batch("INSERT INTO items (id, name, file_type, file_path) VALUES (42, 'image', 1, 'example.jpg'); INSERT INTO tags (id, name, creator) VALUES (1, 'original', 1); INSERT INTO item_tags (item_id, tag_id, creator) VALUES (42, 1, 1);").unwrap();
        conn.execute_batch(MIGRATIONS[14].sql).unwrap();
        let tag: (String, String) = conn
            .query_row("SELECT name, aliases FROM tags WHERE id = 1", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })
            .unwrap();
        assert_eq!(tag, ("original".into(), "[]".into()));
        assert_eq!(
            conn.query_row(
                "SELECT COUNT(*) FROM item_tags WHERE item_id = 42 AND tag_id = 1",
                [],
                |row| row.get::<_, i64>(0)
            )
            .unwrap(),
            1
        );
    }

    #[test]
    fn initialization_creates_schema_migrations_job_schema_and_indexes() {
        let root = std::env::temp_dir().join(format!("picfolio-db-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("database.db");
        init_db(path.to_str().unwrap()).unwrap();
        let conn = Connection::open(&path).unwrap();
        let migration_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        let jobs_table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'jobs'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let browser_pairings_table: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = 'browser_pairings'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let job_index: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_jobs_status_scheduled_at'", [], |row| row.get(0)).unwrap();
        let soft_delete_index: i64 = conn.query_row("SELECT COUNT(*) FROM sqlite_master WHERE type = 'index' AND name = 'idx_items_deleted_at_id'", [], |row| row.get(0)).unwrap();
        let user_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM users", [], |row| row.get(0))
            .unwrap();
        assert_eq!(migration_count, MIGRATIONS.len() as i64);
        assert_eq!(jobs_table, 1);
        assert_eq!(browser_pairings_table, 0);
        assert!(table_exists(&conn, "external_credentials").unwrap());
        assert!(!table_exists(&conn, "pixiv_credentials").unwrap());
        assert!(!table_exists(&conn, "browser_devices").unwrap());
        assert!(!table_exists(&conn, "browser_connections").unwrap());
        assert!(!column_exists(&conn, "intakes", "origin_device_id").unwrap());
        assert_eq!(job_index, 1);
        assert_eq!(soft_delete_index, 1);
        assert_eq!(user_count, 0);
        drop(conn);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn initialization_is_idempotent_after_migrations_are_recorded() {
        let root =
            std::env::temp_dir().join(format!("picfolio-db-idempotency-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("database.db");
        init_db(path.to_str().unwrap()).unwrap();
        init_db(path.to_str().unwrap()).unwrap();
        let conn = Connection::open(&path).unwrap();
        let migration_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert_eq!(migration_count, MIGRATIONS.len() as i64);
        drop(conn);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn initialization_populates_missing_item_index_statistics() {
        let database = TestDatabase::new();
        database.insert_item("image", FileType::PNG);
        let conn = database.pool.get().unwrap();
        let path: String = conn
            .query_row("PRAGMA database_list", [], |row| row.get(2))
            .unwrap();
        let read_stat_count = |conn: &Connection| {
            conn.query_row(
                "SELECT COUNT(*) FROM sqlite_stat1 WHERE tbl = 'items'
                 AND idx IN ('idx_items_created_at_id', 'idx_items_added_at')",
                [],
                |row| row.get::<_, i64>(0),
            )
            .unwrap()
        };
        assert_eq!(read_stat_count(&conn), 0);
        drop(conn);

        init_db(&path).unwrap();

        let reopened = Connection::open(&path).unwrap();
        assert_eq!(read_stat_count(&reopened), 2);
    }

    #[test]
    fn pixiv_migration_preserves_items_but_discards_old_intakes() {
        let root =
            std::env::temp_dir().join(format!("picfolio-pixiv-migration-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("database.db");
        let conn = Connection::open(&path).unwrap();
        ensure_schema_migrations_table(&conn).unwrap();
        for migration in &MIGRATIONS[..11] {
            conn.execute_batch(migration.sql).unwrap();
            record_migration(&conn, migration.version, migration.name).unwrap();
        }
        conn.execute(
            "INSERT INTO users (id, username, password_hash, role) VALUES (1, 'admin', 'hash', 5)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO items (id, name, file_type, file_path) VALUES (5, 'existing', 1, 'existing.png')", []).unwrap();
        conn.execute("INSERT INTO browser_devices (device_id, owner_user_id, token_hash, created_at) VALUES ('old-device', 1, 'old-token-hash', 1)", []).unwrap();
        conn.execute("INSERT INTO browser_connections (device_id, provider, auth_state, last_synced_at) VALUES ('old-device', 'pixiv', 'old-state', 1)", []).unwrap();
        conn.execute(
            "INSERT INTO intakes (id, owner_user_id, origin_device_id, source_kind, provider, trigger_type, destination, source_url, original_url, item_id, status, created_at, updated_at) VALUES (7, 1, 'old-device', 'browser_bridge', 'pixiv', 'manual', 'auto_import', 'https://www.pixiv.net/artworks/1', 'https://i.pximg.net/a.png', 5, 'imported', 1, 1)",
            [],
        ).unwrap();
        drop(conn);

        init_db(path.to_str().unwrap()).unwrap();
        let conn = Connection::open(&path).unwrap();
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM intakes", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert!(column_exists(&conn, "intakes", "media_json").unwrap());
        assert!(!column_exists(&conn, "intakes", "original_url").unwrap());
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM items WHERE id = 5", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert!(!table_exists(&conn, "browser_devices").unwrap());
        assert!(table_exists(&conn, "external_credentials").unwrap());
        assert!(!table_exists(&conn, "pixiv_credentials").unwrap());
        drop(conn);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn before_start_backfill_hides_history_without_losing_deduplication_rows() {
        let database = TestDatabase::new();
        let conn = database.pool.get().unwrap();
        conn.execute(
            "INSERT INTO jobs (id, kind, status, trigger_type, payload, created_at) VALUES ('periodic-pixiv-scan-0', 'pixiv_artist_scan', 'queued', 'periodic', '{}', 10)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, created_at, updated_at) VALUES (1, 'pixiv', 'old-work', 'https://www.pixiv.net/artworks/1', 'before_start', 10, 20)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, created_at, updated_at) VALUES (1, 'pixiv', 'new-work', 'https://www.pixiv.net/artworks/2', 'staged', 10, 20)",
            [],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO intakes (owner_user_id, provider, source_key, source_url, origin_job_id, origin_key, status, created_at, updated_at) VALUES (1, 'pixiv', 'queued-old', 'https://www.pixiv.net/artworks/3', 'periodic-pixiv-scan-0', '75', 'queued', 10, 20)",
            [],
        )
        .unwrap();
        conn.execute_batch(include_str!(
            "../migrations/0014_hide_before_start_intakes.sql"
        ))
        .unwrap();
        let old_hidden: Option<i64> = conn
            .query_row(
                "SELECT history_hidden_at FROM intakes WHERE source_key = 'old-work'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let new_hidden: Option<i64> = conn
            .query_row(
                "SELECT history_hidden_at FROM intakes WHERE source_key = 'new-work'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(old_hidden, Some(20));
        assert_eq!(new_hidden, None);
        let paused: (String, Option<i64>) = conn
            .query_row(
                "SELECT status, history_hidden_at FROM intakes WHERE source_key = 'queued-old'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(paused, ("legacy_backfill_paused".into(), Some(20)));
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM intakes", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            3
        );
    }

    #[test]
    fn initialization_adopts_legacy_database_and_applies_missing_migrations() {
        let root = std::env::temp_dir().join(format!("picfolio-migration-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("database.db");
        let conn = Connection::open(&path).unwrap();
        conn.execute_batch(r#"
            CREATE TABLE config (key TEXT PRIMARY KEY, value TEXT NOT NULL);
            INSERT INTO config (key, value) VALUES ('version', '0.1.9');
            CREATE TABLE users (id INTEGER PRIMARY KEY, username TEXT UNIQUE NOT NULL, password_hash TEXT NOT NULL, role INTEGER NOT NULL);
            CREATE TABLE items (id INTEGER PRIMARY KEY, name TEXT NOT NULL, created_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP, updated_at DATETIME NOT NULL DEFAULT CURRENT_TIMESTAMP, source_url TEXT, width INTEGER, height INTEGER, duration INTEGER, file_type INTEGER NOT NULL, file_path TEXT NOT NULL, file_size INTEGER, creator INTEGER, hash TEXT UNIQUE);
            CREATE TABLE tags (id INTEGER PRIMARY KEY, name TEXT NOT NULL, parent_id INTEGER, creator INTEGER NOT NULL, is_delete BOOLEAN DEFAULT FALSE, created_at DATETIME DEFAULT CURRENT_TIMESTAMP, updated_at DATETIME DEFAULT CURRENT_TIMESTAMP);
            CREATE TABLE item_tags (id INTEGER PRIMARY KEY, item_id INTEGER NOT NULL, tag_id INTEGER NOT NULL, creator INTEGER NOT NULL, created_at DATETIME DEFAULT CURRENT_TIMESTAMP);
            CREATE INDEX idx_items_created_at_id ON items(created_at DESC, id DESC);
            CREATE INDEX idx_item_tags_tag_id_item_id ON item_tags(tag_id, item_id);
            CREATE UNIQUE INDEX ux_item_tags_item_id_tag_id ON item_tags(item_id, tag_id);
        "#).unwrap();
        drop(conn);

        assert_eq!(
            init_db(path.to_str().unwrap()).unwrap(),
            Some("0.1.9".into())
        );
        let conn = Connection::open(&path).unwrap();
        let migration_count: i64 = conn
            .query_row("SELECT COUNT(*) FROM schema_migrations", [], |row| {
                row.get(0)
            })
            .unwrap();
        assert!(column_exists(&conn, "items", "diff_cover_id").unwrap());
        assert!(column_exists(&conn, "items", "deleted_at").unwrap());
        assert!(column_exists(&conn, "items", "deleted_by").unwrap());
        assert!(column_exists(&conn, "config", "default_value").unwrap());
        assert!(table_exists(&conn, "jobs").unwrap());
        assert_eq!(migration_count, MIGRATIONS.len() as i64);
        drop(conn);
        fs::remove_dir_all(root).unwrap();
    }
}

#[cfg(test)]
mod following_upgrade_tests {
    use super::*;
    use serde_json::json;
    fn legacy() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        for m in &MIGRATIONS[..21] {
            conn.execute_batch(m.sql).unwrap();
        }
        conn.execute(
            "INSERT INTO users(id,username,password_hash,role) VALUES(1,'test','hash',5)",
            [],
        )
        .unwrap();
        conn.execute("INSERT INTO external_credentials(id,owner_user_id,provider,display_name,encrypted_secret,is_default,created_at,updated_at) VALUES('cred',1,'pixiv','test','preserved',1,1,2)",[]).unwrap();
        conn
    }
    #[test]
    fn upgrade_preserves_queue_credentials_pause_schedule_and_foreign_keys() {
        let mut conn = legacy();
        conn.execute_batch("INSERT INTO jobs(id,kind,status,trigger_type,checkpoint,scheduled_at,paused,created_at) VALUES('fetch','fetch_intake','queued','periodic','{}',9000,1,1),('scan','subscription_scan','queued','periodic','{\"retry_at\":10000}',8000,0,1),('manual','eagle_import','queued','manual','{}',0,0,1); INSERT INTO subscriptions(owner_user_id,provider,subject_type,external_id,display_name,config_json,state_json,created_at,updated_at) VALUES(1,'pixiv','author','7','Author','{}','{}',1,1); INSERT INTO intakes(owner_user_id,provider,source_key,source_url,origin_job_id,origin_key,status,media_json,created_at,updated_at) VALUES(1,'pixiv','work','https://example.test','fetch','7','staged','[]',1,1);").unwrap();
        let tx = conn.transaction().unwrap();
        tx.execute_batch(MIGRATIONS[21].sql).unwrap();
        following_migration::migrate(&tx, 100).unwrap();
        tx.commit().unwrap();
        assert!(!table_exists(&conn, "subscriptions").unwrap());
        assert!(!table_exists(&conn, "subscription_intakes").unwrap());
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM jobs", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            2
        );
        let row: (String, String, String) = conn
            .query_row(
                "SELECT status,origin_job_id,metadata_json FROM intakes",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
            )
            .unwrap();
        assert_eq!(row.0, "staged");
        assert_eq!(row.1, "periodic-crawler-0");
        let metadata: serde_json::Value = serde_json::from_str(&row.2).unwrap();
        assert_eq!(metadata["author_name"], "Author");
        assert_eq!(metadata["credential_id"], "cred");
        let (pause, raw): (bool, String) = conn
            .query_row(
                "SELECT paused,checkpoint FROM jobs WHERE kind='crawler'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        let cp: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert!(pause);
        assert_eq!(cp["next_download_at"], 9000);
        assert_eq!(cp["provider_backoff"]["pixiv"]["retry_at"], 10000);
        let credential: (String, bool) = conn
            .query_row(
                "SELECT encrypted_secret,sync_enabled FROM external_credentials",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(credential, ("preserved".into(), false));
        assert_eq!(
            conn.prepare("PRAGMA foreign_key_check")
                .unwrap()
                .query([])
                .unwrap()
                .next()
                .unwrap()
                .map(|_| json!(true)),
            None
        );
    }
    #[test]
    fn invalid_legacy_checkpoint_rolls_back_schema_and_keeps_subscriptions() {
        let mut conn = legacy();
        conn.execute("INSERT INTO jobs(id,kind,status,trigger_type,checkpoint,created_at) VALUES('old','fetch_intake','queued','periodic','invalid',1)",[]).unwrap();
        {
            let tx = conn.transaction().unwrap();
            tx.execute_batch(MIGRATIONS[21].sql).unwrap();
            assert!(following_migration::migrate(&tx, 100).is_err());
        }
        assert!(table_exists(&conn, "subscriptions").unwrap());
        assert!(!column_exists(&conn, "external_credentials", "sync_enabled").unwrap());
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM jobs", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}
