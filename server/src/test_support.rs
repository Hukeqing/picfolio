use crate::common::env::{
    AppConfig, EncryptionConfig, Environment, JobConfig, LegacyBrowserConfig, LoggingConfig,
    PixivConfig, StorageConfig,
};
use crate::common::file_type::FileType;
use crate::db::{self, DbPool};
use rusqlite::params;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use uuid::Uuid;

pub const TEST_ADMIN_PASSWORD: &str = "fixture-only-admin-password";

pub struct TestDatabase {
    pub pool: DbPool,
    root: PathBuf,
}

impl TestDatabase {
    pub fn new() -> Self {
        let database = Self::without_admin();
        crate::service::user_service::UserService::new(database.pool.clone())
            .initialize_admin(Some(TEST_ADMIN_PASSWORD))
            .expect("test administrator must initialize");
        database
    }

    pub fn without_admin() -> Self {
        let root = std::env::temp_dir().join(format!("picfolio-test-{}", Uuid::new_v4()));
        fs::create_dir_all(&root).expect("test root must be created");
        let path = root.join("database.db");
        db::init_db(path.to_str().expect("test database path must be UTF-8"))
            .expect("test database must initialize");
        let pool = db::DbPool::builder()
            .max_size(8)
            .build(db::SqliteManager::new(&path))
            .expect("test database pool must initialize");
        pool.get().unwrap().execute("DELETE FROM jobs", []).unwrap();
        Self { pool, root }
    }

    pub fn config(&self) -> Arc<AppConfig> {
        Arc::new(AppConfig {
            crawler: Default::default(),
            env: Environment::Test,
            storage: StorageConfig {
                root: self.root.to_string_lossy().into_owned(),
                data_dir: "data".into(),
                cache_dir: "cache".into(),
            },
            logging: LoggingConfig { dir: "logs".into() },
            pixiv: PixivConfig {
                request_interval_ms: 3000,
                encryption: EncryptionConfig {
                    key: "test-pixiv-encryption-key".into(),
                },
            },
            channel: Default::default(),
            browser: LegacyBrowserConfig::default(),
            jobs: JobConfig::default(),
            events: crate::common::env::EventConfig::default(),
        })
    }

    pub fn insert_item(&self, name: &str, file_type: FileType) -> i64 {
        let conn = self.pool.get().expect("test database connection");
        let unique = Uuid::new_v4().to_string();
        conn.execute(
            r#"
            INSERT INTO items (
                name, created_at, updated_at, source_url, width, height,
                file_type, file_path, file_size, creator, hash
            ) VALUES (?1, ?2, ?2, '[]', 1, 1, ?3, ?4, 1, 1, ?5)
            "#,
            params![
                name,
                chrono::Utc::now().timestamp(),
                file_type as i32,
                format!("{}.bin", unique),
                unique
            ],
        )
        .expect("test item must be inserted");
        conn.last_insert_rowid()
    }

    pub fn insert_tag(&self, name: &str) -> i64 {
        let conn = self.pool.get().expect("test database connection");
        let now = chrono::Utc::now().timestamp();
        conn.execute(
            "INSERT INTO tags (name, parent_id, creator, is_delete, created_at, updated_at) VALUES (?1, NULL, 1, 0, ?2, ?2)",
            params![name, now],
        )
        .expect("test tag must be inserted");
        conn.last_insert_rowid()
    }

    pub fn bind_tag(&self, item_id: i64, tag_id: i64) {
        let conn = self.pool.get().expect("test database connection");
        conn.execute(
            "INSERT INTO item_tags (item_id, tag_id, creator, created_at) VALUES (?1, ?2, 1, ?3)",
            params![item_id, tag_id, chrono::Utc::now().timestamp()],
        )
        .expect("test item tag must be inserted");
    }

    pub fn item_tag_ids(&self, item_id: i64) -> Vec<i64> {
        let conn = self.pool.get().expect("test database connection");
        let mut stmt = conn
            .prepare("SELECT tag_id FROM item_tags WHERE item_id = ?1 ORDER BY tag_id")
            .unwrap();
        stmt.query_map(params![item_id], |row| row.get(0))
            .unwrap()
            .collect::<Result<Vec<_>, _>>()
            .unwrap()
    }

    pub fn diff_cover_id(&self, item_id: i64) -> Option<i64> {
        self.pool
            .get()
            .unwrap()
            .query_row(
                "SELECT diff_cover_id FROM items WHERE id = ?1",
                params![item_id],
                |row| row.get(0),
            )
            .unwrap()
    }
}

impl Drop for TestDatabase {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}
