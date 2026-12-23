use crate::common::hash_password;
use crate::common::response::KError;
use crate::db::DbPool;
use crate::service::common::{common_insert, common_select};
use num_enum::TryFromPrimitive;
use rusqlite::{OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::time::{Instant, SystemTime, UNIX_EPOCH};
use uuid::Uuid;

pub const SESSION_LIFETIME_SECONDS: i64 = 7 * 24 * 60 * 60;
pub const INITIAL_ADMIN_PASSWORD_ENV: &str = "PICFOLIO_INITIAL_ADMIN_PASSWORD";

// Fingerprint of the stored hash used by the former fixed bootstrap account.
const LEGACY_ADMIN_HASH_FINGERPRINT: &str =
    "5abfb020dcac6340669f1b0ea0c03f17be5f903ca600cf65d72af9a7f99627d3";

// region struct

#[repr(i32)]
#[derive(Copy, Clone, PartialEq, Eq, PartialOrd, Serialize, Deserialize, TryFromPrimitive)]
pub enum UserRole {
    UNKNOWN = 1, // can not see or visit anything
    VISITOR = 2, // can see or visit things but can not modify anything
    USER = 3,    // can see or visit things and can add tag or delete tag which added self
    MANAGER = 4, // can do anything expect register or change user role
    ADMIN = 5,   // can do anything
}

#[derive(Copy, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MenuCode {
    Pictures,
    Similar,
    Tags,
    Intakes,
    Channels,
    Trash,
    Settings,
}

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct MenuItem {
    pub code: MenuCode,
    pub name: String,
    pub sub_menu: Vec<MenuItem>,
}

impl MenuItem {
    pub fn leaf(code: MenuCode, name: &str) -> Self {
        Self {
            code,
            name: name.to_string(),
            sub_menu: Vec::new(),
        }
    }
}

impl UserRole {
    pub fn menu_entries(self) -> Vec<MenuItem> {
        let pictures = MenuItem::leaf(MenuCode::Pictures, "图片库");
        let similar = MenuItem::leaf(MenuCode::Similar, "相似图片");
        let tags = MenuItem::leaf(MenuCode::Tags, "标签");
        let intakes = MenuItem::leaf(MenuCode::Intakes, "收集");
        let trash = MenuItem::leaf(MenuCode::Trash, "回收站");
        let settings = MenuItem::leaf(MenuCode::Settings, "设置");
        match self {
            UserRole::ADMIN => vec![
                pictures,
                similar,
                tags,
                intakes,
                MenuItem::leaf(MenuCode::Channels, "渠道"),
                trash,
                settings,
            ],
            UserRole::MANAGER => vec![pictures, similar, tags, trash],
            UserRole::USER => vec![pictures, similar, tags],
            UserRole::VISITOR => vec![pictures, similar],
            UserRole::UNKNOWN => Vec::new(),
        }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct User {
    pub id: i32,
    pub username: String,
    pub password: String,
    pub role: UserRole,
}

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct SessionToken {
    pub token_hash: String,
    pub created_at: i64,
    pub expires_at: i64,
}

impl User {
    pub fn from(row: &rusqlite::Row) -> Result<User, rusqlite::Error> {
        let user_role = row
            .get::<usize, i32>(3)
            .map(|x| UserRole::try_from(x).unwrap_or(UserRole::UNKNOWN))
            .unwrap_or(UserRole::UNKNOWN);
        Ok(User {
            id: row.get(0)?,
            username: row.get(1)?,
            password: row.get(2)?,
            role: user_role,
        })
    }
}

// endregion

// region service

#[derive(Clone)]
pub struct UserService {
    db: DbPool,
}

impl UserService {
    pub fn new(db: DbPool) -> Self {
        Self { db }
    }

    pub fn initialize_admin(&self, password: Option<&str>) -> Result<(), KError> {
        let database_error =
            |error: rusqlite::Error| KError::InternalServerError(error.to_string());
        let mut conn = self
            .db
            .get()
            .map_err(|error| KError::InternalServerError(format!("DB pool error: {error}")))?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(database_error)?;
        let (has_users, first_password_hash): (bool, Option<String>) = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM users), (SELECT password_hash FROM users WHERE id = 1)",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .map_err(database_error)?;
        let uses_legacy_password = first_password_hash.is_some_and(|hash| {
            format!("{:x}", Sha256::digest(hash.as_bytes())) == LEGACY_ADMIN_HASH_FINGERPRINT
        });
        if has_users && !uses_legacy_password {
            return Ok(());
        }
        let password = password
            .filter(|value| value.trim().chars().count() >= 16)
            .ok_or_else(|| {
                let reason = if uses_legacy_password {
                    "The original account still uses the former default password."
                } else {
                    "The database has no users."
                };
                KError::BadRequest(format!(
                    "{reason} Set {INITIAL_ADMIN_PASSWORD_ENV} to a password with at least 16 characters."
                ))
            })?;
        let password_hash = hash_password(password);
        if uses_legacy_password {
            tx.execute(
                "UPDATE users SET password_hash = ?1, session_tokens = '[]' WHERE id = 1",
                [password_hash],
            )
            .map_err(database_error)?;
        } else {
            tx.execute(
                "INSERT INTO users (id, username, password_hash, role) VALUES (1, 'admin', ?1, ?2)",
                params![password_hash, UserRole::ADMIN as i32],
            )
            .map_err(database_error)?;
        }
        tx.commit().map_err(database_error)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;

    #[test]
    fn initial_admin_requires_a_password_and_restart_preserves_an_existing_account() {
        use crate::common::check_password;
        use crate::test_support::TEST_ADMIN_PASSWORD;

        let database = TestDatabase::without_admin();
        let service = UserService::new(database.pool.clone());
        for password in [None, Some("short"), Some("                    ")] {
            assert!(matches!(
                service.initialize_admin(password),
                Err(KError::BadRequest(_))
            ));
            assert!(service.get_by_name(&"admin".into()).is_err());
        }

        service.initialize_admin(Some(TEST_ADMIN_PASSWORD)).unwrap();
        let first = service.get_by_name(&"admin".into()).unwrap();
        assert_eq!(first.id, 1);
        assert!(first.role == UserRole::ADMIN);
        assert!(check_password(TEST_ADMIN_PASSWORD, &first.password));
        let session = service.create_session(first.id).unwrap();
        service.initialize_admin(None).unwrap();
        service
            .initialize_admin(Some("another-test-admin-password"))
            .unwrap();
        assert_eq!(
            service.get_by_name(&"admin".into()).unwrap().password,
            first.password
        );
        assert!(service.get_by_session_token(&session).unwrap().is_some());
    }

    #[test]
    fn role_menus_only_expose_authorized_sections() {
        assert!(UserRole::UNKNOWN.menu_entries().is_empty());
        assert_eq!(UserRole::VISITOR.menu_entries().len(), 2);
        assert_eq!(UserRole::USER.menu_entries().len(), 3);
        assert_eq!(UserRole::MANAGER.menu_entries().len(), 4);
        assert_eq!(UserRole::ADMIN.menu_entries().len(), 7);
    }

    #[test]
    fn renaming_admin_preserves_identity_password_sessions_and_restart() {
        let database = TestDatabase::new();
        let service = UserService::new(database.pool.clone());
        let original = service.get_by_name(&"admin".into()).unwrap();
        let token = service.create_session(original.id).unwrap();
        assert_eq!(
            service.update_username("admin", " 管理员 ").unwrap(),
            "管理员"
        );
        let renamed = service.get_by_name(&"管理员".into()).unwrap();
        assert_eq!(renamed.id, original.id);
        assert_eq!(renamed.password, original.password);
        assert!(renamed.role == original.role);
        assert!(service.get_by_name(&"admin".into()).is_err());
        assert_eq!(
            service
                .get_by_session_token(&token)
                .unwrap()
                .unwrap()
                .username,
            "管理员"
        );
        let path: String = database
            .pool
            .get()
            .unwrap()
            .query_row("PRAGMA database_list", [], |row| row.get(2))
            .unwrap();
        crate::db::init_db(&path).unwrap();
        service.initialize_admin(None).unwrap();
        assert!(service.get_by_name(&"admin".into()).is_err());
        assert_eq!(
            service.get_by_name(&"管理员".into()).unwrap().id,
            original.id
        );
    }

    #[test]
    fn username_changes_reject_invalid_and_occupied_names_without_losing_sessions() {
        let database = TestDatabase::new();
        let service = UserService::new(database.pool.clone());
        service
            .insert_user(&"other".into(), &"hash".into())
            .unwrap();
        let user = service.get_by_name(&"other".into()).unwrap();
        let token = service.create_session(user.id).unwrap();
        assert!(matches!(
            service.update_username("other", "admin"),
            Err(KError::Conflict(_))
        ));
        for name in [" ".to_owned(), "a".repeat(65), "a\nb".to_owned()] {
            assert!(matches!(
                service.update_username("other", &name),
                Err(KError::BadRequest(_))
            ));
        }
        assert!(matches!(
            service.update_username("missing", "next"),
            Err(KError::BadRequest(_))
        ));
        assert_eq!(
            service
                .get_by_session_token(&token)
                .unwrap()
                .unwrap()
                .username,
            "other"
        );
        service.update_username("other", "other").unwrap();
        service.update_username("other", "new-other").unwrap();
        assert_eq!(
            service
                .get_by_session_token(&token)
                .unwrap()
                .unwrap()
                .username,
            "new-other"
        );
    }

    #[test]
    fn user_updates_report_missing_users_and_persist_changes() {
        let database = TestDatabase::new();
        let service = UserService::new(database.pool.clone());
        service
            .insert_user(&"alice".into(), &"initial-hash".into())
            .unwrap();

        service
            .update_password_by_name("alice", "next-hash")
            .unwrap();
        service
            .update_role_by_name("alice", UserRole::MANAGER)
            .unwrap();
        let user = service.get_by_name(&"alice".into()).unwrap();
        assert_eq!(user.password, "next-hash");
        assert!(user.role == UserRole::MANAGER);

        assert!(matches!(
            service.update_password_by_name("missing", "hash"),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.update_role_by_name("missing", UserRole::USER),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn persisted_sessions_support_multiple_tokens_and_password_changes_revoke_them() {
        let database = TestDatabase::new();
        let service = UserService::new(database.pool.clone());
        let admin = service.get_by_name(&"admin".to_string()).unwrap();
        let first = service.create_session(admin.id).unwrap();
        let second = service.create_session(admin.id).unwrap();

        assert!(service.get_by_session_token(&first).unwrap().is_some());
        assert!(service.get_by_session_token(&second).unwrap().is_some());
        assert_ne!(first, second);

        service
            .update_password_by_name("admin", "next-hash")
            .unwrap();
        assert!(service.get_by_session_token(&first).unwrap().is_none());
        assert!(service.get_by_session_token(&second).unwrap().is_none());
    }

    #[test]
    fn session_tokens_store_hashes_not_raw_values() {
        let database = TestDatabase::new();
        let service = UserService::new(database.pool.clone());
        let admin = service.get_by_name(&"admin".to_string()).unwrap();
        let token = service.create_session(admin.id).unwrap();
        let stored: String = database
            .pool
            .get()
            .unwrap()
            .query_row(
                "SELECT session_tokens FROM users WHERE id = ?1",
                [admin.id],
                |row| row.get(0),
            )
            .unwrap();
        let sessions: Vec<SessionToken> = serde_json::from_str(&stored).unwrap();

        assert_eq!(sessions.len(), 1);
        assert_ne!(sessions[0].token_hash, token);
        assert_eq!(sessions[0].token_hash, hash_session_token(&token));
        assert!(sessions[0].expires_at > sessions[0].created_at);
    }
}

impl UserService {
    pub fn get_by_name(&self, username: &String) -> Result<User, KError> {
        common_select(
            self.db.clone(),
            "SELECT * FROM users WHERE username = ?1",
            [username.as_str()],
            User::from,
        )
    }

    pub fn insert_user(&self, username: &String, password: &String) -> Result<(), KError> {
        common_insert(
            self.db.clone(),
            "INSERT INTO users (username, password_hash, role) VALUES (?1, ?2, ?3)",
            (username.as_str(), password.as_str(), UserRole::USER as i32),
        )
    }

    pub fn create_session(&self, user_id: i32) -> Result<String, KError> {
        let token = Uuid::new_v4().to_string();
        let now = current_timestamp();
        let session = SessionToken {
            token_hash: hash_session_token(&token),
            created_at: now,
            expires_at: now + SESSION_LIFETIME_SECONDS,
        };
        let mut conn = self
            .db
            .get()
            .map_err(|error| KError::InternalServerError(format!("DB pool error: {error}")))?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        let stored: Option<String> = tx
            .query_row(
                "SELECT session_tokens FROM users WHERE id = ?1",
                [user_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        let Some(stored) = stored else {
            return Err(KError::BadRequest("User not found".into()));
        };
        let mut sessions = parse_session_tokens(&stored);
        sessions.retain(|entry| entry.expires_at > now);
        sessions.push(session);
        let serialized = serde_json::to_string(&sessions)
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        tx.execute(
            "UPDATE users SET session_tokens = ?1 WHERE id = ?2",
            params![serialized, user_id],
        )
        .map_err(|error| KError::InternalServerError(error.to_string()))?;
        tx.commit()
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        Ok(token)
    }

    pub fn get_by_session_token(&self, token: &str) -> Result<Option<User>, KError> {
        let token_hash = hash_session_token(token);
        let now = current_timestamp();
        let conn = self
            .db
            .get()
            .map_err(|error| KError::InternalServerError(format!("DB pool error: {error}")))?;
        let mut statement = conn
            .prepare("SELECT id, username, password_hash, role, session_tokens FROM users WHERE session_tokens != '[]'")
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        let users = statement
            .query_map([], |row| Ok((User::from(row)?, row.get::<_, String>(4)?)))
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        for entry in users {
            let (user, sessions) =
                entry.map_err(|error| KError::InternalServerError(error.to_string()))?;
            if parse_session_tokens(&sessions)
                .iter()
                .any(|session| session.expires_at > now && session.token_hash == token_hash)
            {
                return Ok(Some(user));
            }
        }
        Ok(None)
    }

    pub fn update_username(&self, username: &str, new_username: &str) -> Result<String, KError> {
        let username = username.trim();
        let next = new_username.trim();
        if username.is_empty()
            || next.is_empty()
            || next.chars().count() > 64
            || next.chars().any(char::is_control)
        {
            return Err(KError::BadRequest(
                "用户名不能为空，新用户名最多 64 个字符且不能包含控制字符".into(),
            ));
        }
        let mut conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let tx = conn
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let id: Option<i32> = tx
            .query_row(
                "SELECT id FROM users WHERE username = ?1",
                [username],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let id = id.ok_or_else(|| KError::BadRequest("用户不存在".into()))?;
        let occupied: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM users WHERE username = ?1 AND id != ?2)",
                params![next, id],
                |row| row.get(0),
            )
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        if occupied {
            return Err(KError::Conflict("该用户名已被使用".into()));
        }
        tx.execute(
            "UPDATE users SET username = ?1 WHERE id = ?2",
            params![next, id],
        )
        .map_err(|e| KError::InternalServerError(e.to_string()))?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        Ok(next.to_owned())
    }

    pub fn update_password_by_name(&self, username: &str, password: &str) -> Result<(), KError> {
        let t0 = Instant::now();
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let get_cost = t0.elapsed();
        if get_cost.as_millis() >= 200 {
            log::info!("db.get() cost: {:?} (update_password_by_name)", get_cost);
        }
        let t1 = Instant::now();
        let rows = conn
            .execute(
                "UPDATE users SET password_hash = ?1, session_tokens = '[]' WHERE username = ?2",
                params![password, username],
            )
            .map_err(|e| format!("Error execute: {}", e))?;
        let exec_cost = t1.elapsed();
        if exec_cost.as_millis() >= 200 {
            log::info!("db.execute cost: {:?} (update_password_by_name)", exec_cost);
        }
        if rows == 0 {
            return Err(KError::BadRequest("User not found".into()));
        }
        Ok(())
    }

    pub fn update_role_by_name(&self, username: &str, role: UserRole) -> Result<(), KError> {
        let t0 = Instant::now();
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let get_cost = t0.elapsed();
        if get_cost.as_millis() >= 200 {
            log::info!("db.get() cost: {:?} (update_role_by_name)", get_cost);
        }
        let t1 = Instant::now();
        let rows = conn
            .execute(
                "UPDATE users SET role = ?1, session_tokens = '[]' WHERE username = ?2",
                params![role as i32, username],
            )
            .map_err(|e| format!("Error execute: {}", e))?;
        let exec_cost = t1.elapsed();
        if exec_cost.as_millis() >= 200 {
            log::info!("db.execute cost: {:?} (update_role_by_name)", exec_cost);
        }
        if rows == 0 {
            return Err(KError::BadRequest("User not found".into()));
        }
        Ok(())
    }
}

fn hash_session_token(token: &str) -> String {
    let mut hasher = Sha256::new();
    hasher.update(token.as_bytes());
    format!("{:x}", hasher.finalize())
}

fn parse_session_tokens(value: &str) -> Vec<SessionToken> {
    serde_json::from_str(value).unwrap_or_else(|error| {
        log::warn!("Ignoring malformed user session token list: {error}");
        Vec::new()
    })
}

fn current_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

// endregion
