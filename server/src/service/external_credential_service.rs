use crate::common::credential_fields::{CredentialFields, cookie_header, parse_cookie_header};
use crate::common::response::KError;
use crate::crawler::transport::PixivSessionCookie;
use crate::db::DbPool;
use chrono::Utc;
use ring::aead::{self, Aad, LessSafeKey, Nonce, UnboundKey};
use ring::rand::{SecureRandom, SystemRandom};
use rusqlite::{OptionalExtension, TransactionBehavior, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use uuid::Uuid;

const COLUMNS: &str =
    "id,owner_user_id,provider,display_name,is_default,created_at,updated_at,version";

#[derive(Clone)]
pub struct ExternalCredentialService {
    db: DbPool,
    key: Arc<[u8; 32]>,
}

/// Responses expose field names only, never values or ciphertext.
#[derive(Serialize)]
pub struct CredentialSummary {
    pub id: String,
    pub owner_user_id: i32,
    pub provider: String,
    pub display_name: String,
    pub is_default: bool,
    pub created_at: i64,
    pub updated_at: i64,
    pub version: i64,
    pub field_names: Vec<String>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub enum CredentialInput {
    Fields(CredentialFields),
    // Compatibility for the original PHPSESSID API and previously saved clients.
    Text(String),
}
impl From<String> for CredentialInput {
    fn from(s: String) -> Self {
        Self::Text(s)
    }
}
impl From<&str> for CredentialInput {
    fn from(s: &str) -> Self {
        Self::Text(s.into())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CreateCredential {
    pub provider: String,
    pub display_name: String,
    pub secret: CredentialInput,
    #[serde(default)]
    pub make_default: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateCredential {
    pub expected_version: i64,
    pub display_name: Option<String>,
    pub secret: Option<CredentialInput>,
    #[serde(default)]
    pub remove_fields: Vec<String>,
}
#[derive(Serialize)]
pub struct CredentialPage {
    pub items: Vec<CredentialSummary>,
    pub page: i64,
    pub page_size: i64,
    pub total: i64,
}

#[derive(Serialize)]
pub struct CredentialProvider {
    pub key: &'static str,
    pub label: &'static str,
    pub instructions: &'static str,
    pub suggested_fields: Vec<&'static str>,
    pub supports_following: bool,
}
pub fn providers() -> Vec<CredentialProvider> {
    vec![CredentialProvider {
        key: "pixiv",
        label: "Pixiv",
        instructions: "每个字段作为一个 Cookie 键值对使用，仅发送至 www.pixiv.net。必须填写 PHPSESSID，可添加同一登录态所需的其他 Cookie。保存时不在线验证。",
        suggested_fields: vec!["PHPSESSID"],
        supports_following: true,
    }]
}

fn summary(r: &rusqlite::Row<'_>) -> rusqlite::Result<CredentialSummary> {
    Ok(CredentialSummary {
        id: r.get(0)?,
        owner_user_id: r.get(1)?,
        provider: r.get(2)?,
        display_name: r.get(3)?,
        is_default: r.get(4)?,
        created_at: r.get(5)?,
        updated_at: r.get(6)?,
        version: r.get(7)?,
        field_names: vec![],
    })
}
impl ExternalCredentialService {
    pub fn new(db: DbPool, key: &str) -> Result<Self, KError> {
        if key.trim().len() < 16 {
            return Err(KError::InternalServerError(
                "Credential encryption key must contain at least 16 characters".into(),
            ));
        }
        Ok(Self {
            db,
            key: Arc::new(Sha256::digest(key.as_bytes()).into()),
        })
    }
    pub fn list(
        &self,
        owner: i32,
        provider: Option<&str>,
        page: i64,
        page_size: i64,
    ) -> Result<CredentialPage, KError> {
        if page < 1 || !(1..=100).contains(&page_size) {
            return Err(KError::BadRequest("Invalid credential pagination".into()));
        }
        if let Some(p) = provider {
            validate_provider(p)?;
        }
        let offset = (page - 1)
            .checked_mul(page_size)
            .ok_or_else(|| KError::BadRequest("Invalid credential pagination".into()))?;
        let conn = self.db.get().map_err(db_error)?;
        let total=conn.query_row("SELECT COUNT(*) FROM external_credentials WHERE owner_user_id=?1 AND (?2 IS NULL OR provider=?2)",params![owner,provider],|r|r.get(0)).map_err(db_error)?;
        let mut stmt=conn.prepare(&format!("SELECT {COLUMNS},encrypted_secret FROM external_credentials WHERE owner_user_id=?1 AND (?2 IS NULL OR provider=?2) ORDER BY created_at,id LIMIT ?3 OFFSET ?4")).map_err(db_error)?;
        let records = stmt
            .query_map(params![owner, provider, page_size, offset], |r| {
                Ok((summary(r)?, r.get::<_, String>(8)?))
            })
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;
        let items = records
            .into_iter()
            .map(|(m, s)| self.describe(m, &s))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(CredentialPage {
            items,
            page,
            page_size,
            total,
        })
    }
    pub fn get(&self, owner: i32, id: &str) -> Result<CredentialSummary, KError> {
        let conn = self.db.get().map_err(db_error)?;
        self.read_summary(&conn, owner, id)
    }
    #[cfg(test)]
    fn default(&self, owner: i32, provider: &str) -> Result<Option<CredentialSummary>, KError> {
        let conn = self.db.get().map_err(db_error)?;
        self.default_record(&conn, owner, provider)?
            .map(|(m, s)| self.describe(m, &s))
            .transpose()
    }
    pub fn create(&self, owner: i32, input: CreateCredential) -> Result<CredentialSummary, KError> {
        validate_provider(&input.provider)?;
        let name = validate_name(&input.display_name)?;
        let fields = input_fields(&input.provider, input.secret)?;
        validate_fields(&input.provider, &fields)?;
        let id = Uuid::new_v4().to_string();
        let encrypted = self.encrypt(&id, owner, &input.provider, &fields)?;
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let first:bool=tx.query_row("SELECT NOT EXISTS(SELECT 1 FROM external_credentials WHERE owner_user_id=?1 AND provider=?2)",params![owner,input.provider],|r|r.get(0)).map_err(db_error)?;
        if input.make_default || first {
            clear_default(&tx, owner, &input.provider)?;
        }
        let now = Utc::now().timestamp();
        tx.execute("INSERT INTO external_credentials(id,owner_user_id,provider,display_name,encrypted_secret,is_default,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?7)",params![id,owner,input.provider,name,encrypted,input.make_default||first,now]).map_err(db_error)?;
        let result = self.read_summary(&tx, owner, &id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
    pub fn update(
        &self,
        owner: i32,
        id: &str,
        input: UpdateCredential,
    ) -> Result<CredentialSummary, KError> {
        if input.display_name.is_none() && input.secret.is_none() && input.remove_fields.is_empty()
        {
            return Err(KError::BadRequest(
                "Specify a name or credential field change".into(),
            ));
        }
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let (current, stored) = record(&tx, owner, id)?;
        check_version(&current, input.expected_version)?;
        let name = input
            .display_name
            .as_deref()
            .map(validate_name)
            .transpose()?
            .unwrap_or(current.display_name.clone());
        let encrypted = if input.secret.is_some() || !input.remove_fields.is_empty() {
            if input.remove_fields.len() > 100 {
                return Err(KError::BadRequest("Too many removed fields".into()));
            }
            let mut fields = self.decrypt_fields(&current, &stored)?;
            let updates = input
                .secret
                .map(|s| input_fields(&current.provider, s))
                .transpose()?
                .unwrap_or_default();
            if input.remove_fields.iter().any(|k| updates.contains_key(k)) {
                return Err(KError::BadRequest(
                    "Cannot remove and update the same field".into(),
                ));
            }
            for k in input.remove_fields {
                fields.remove(&k);
            }
            fields.extend(updates);
            validate_fields(&current.provider, &fields)?;
            Some(self.encrypt(id, owner, &current.provider, &fields)?)
        } else {
            None
        };
        tx.execute("UPDATE external_credentials SET sync_state_json=CASE WHEN ?2 IS NOT NULL THEN json_set(CASE WHEN json_extract(sync_state_json,'$.blocked')='authentication' THEN json_remove(sync_state_json,'$.blocked','$.error') ELSE sync_state_json END,'$.verify_required',json('true')) ELSE sync_state_json END,next_sync_at=CASE WHEN ?2 IS NOT NULL AND sync_enabled=1 AND json_extract(sync_state_json,'$.blocked')='authentication' THEN ?3 ELSE next_sync_at END,display_name=?1,encrypted_secret=COALESCE(?2,encrypted_secret),updated_at=?3,version=version+1 WHERE id=?4 AND owner_user_id=?5",params![name,encrypted,Utc::now().timestamp(),id,owner]).map_err(db_error)?;
        let result = self.read_summary(&tx, owner, id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
    pub fn set_default(
        &self,
        owner: i32,
        id: &str,
        expected: i64,
    ) -> Result<CredentialSummary, KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let (c, _) = record(&tx, owner, id)?;
        check_version(&c, expected)?;
        if !c.is_default {
            clear_default(&tx, owner, &c.provider)?;
            tx.execute("UPDATE external_credentials SET is_default=1,version=version+1 WHERE id=?1 AND owner_user_id=?2",params![id,owner]).map_err(db_error)?;
        }
        let result = self.read_summary(&tx, owner, id)?;
        tx.commit().map_err(db_error)?;
        Ok(result)
    }
    pub fn delete(&self, owner: i32, id: &str, expected: i64) -> Result<(), KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        check_version(&record(&tx, owner, id)?.0, expected)?;
        tx.execute(
            "DELETE FROM external_credentials WHERE id=?1 AND owner_user_id=?2",
            params![id, owner],
        )
        .map_err(db_error)?;
        tx.commit().map_err(db_error)
    }
    pub(crate) fn secret_by_id(
        &self,
        owner: i32,
        id: &str,
    ) -> Result<(CredentialSummary, String), KError> {
        let conn = self.db.get().map_err(db_error)?;
        let (m, s) = record(&conn, owner, id)?;
        let header = cookie_header(&self.decrypt_fields(&m, &s)?).map_err(|_| crypto_error())?;
        Ok((m, header))
    }
    #[cfg(test)]
    pub(crate) fn secret_for_default(
        &self,
        owner: i32,
        provider: &str,
    ) -> Result<Option<String>, KError> {
        let conn = self.db.get().map_err(db_error)?;
        self.default_record(&conn, owner, provider)?
            .map(|(m, s)| cookie_header(&self.decrypt_fields(&m, &s)?).map_err(|_| crypto_error()))
            .transpose()
    }
    #[cfg(test)]
    fn default_record(
        &self,
        conn: &rusqlite::Connection,
        owner: i32,
        provider: &str,
    ) -> Result<Option<(CredentialSummary, String)>, KError> {
        conn.query_row(&format!("SELECT {COLUMNS},encrypted_secret FROM external_credentials WHERE owner_user_id=?1 AND provider=?2 AND is_default=1"),params![owner,provider],|r|Ok((summary(r)?,r.get(8)?))).optional().map_err(db_error)
    }
    fn read_summary(
        &self,
        conn: &rusqlite::Connection,
        owner: i32,
        id: &str,
    ) -> Result<CredentialSummary, KError> {
        let (m, s) = record(conn, owner, id)?;
        self.describe(m, &s)
    }
    fn describe(
        &self,
        mut m: CredentialSummary,
        stored: &str,
    ) -> Result<CredentialSummary, KError> {
        m.field_names = self.decrypt_fields(&m, stored)?.into_keys().collect();
        Ok(m)
    }
    fn encrypt(
        &self,
        id: &str,
        owner: i32,
        provider: &str,
        fields: &CredentialFields,
    ) -> Result<String, KError> {
        let mut nonce = [0u8; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| crypto_error())?;
        let mut ciphertext = serde_json::to_vec(fields).map_err(|_| crypto_error())?;
        self.aead_key()?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(context(id, owner, provider)),
                &mut ciphertext,
            )
            .map_err(|_| crypto_error())?;
        Ok(format!(
            "v3:{}:{}",
            hex_encode(&nonce),
            hex_encode(&ciphertext)
        ))
    }
    fn decrypt_fields(
        &self,
        current: &CredentialSummary,
        stored: &str,
    ) -> Result<CredentialFields, KError> {
        let (legacy, stored) = if let Some(s) = stored.strip_prefix("legacy-cookie:") {
            (Some("cookie"), s)
        } else if let Some(s) = stored.strip_prefix("legacy-token:") {
            (Some("token"), s)
        } else {
            (None, stored)
        };
        let mut parts = stored.split(':');
        let version = parts.next();
        let aad = match (version, legacy) {
            (Some("v3"), None) => context(&current.id, current.owner_user_id, &current.provider),
            (Some("v2"), Some(kind)) => {
                serde_json::to_vec(&(&current.id, current.owner_user_id, &current.provider, kind))
                    .map_err(|_| crypto_error())?
            }
            (Some("v1"), Some("cookie"))
                if current.provider == "pixiv"
                    && current.id == format!("legacy-pixiv-{}", current.owner_user_id) =>
            {
                current.owner_user_id.to_be_bytes().to_vec()
            }
            _ => return Err(crypto_error()),
        };
        let nonce: [u8; 12] = hex_decode(parts.next().unwrap_or_default())?
            .try_into()
            .map_err(|_| crypto_error())?;
        let mut ciphertext = hex_decode(parts.next().unwrap_or_default())?;
        if parts.next().is_some() {
            return Err(crypto_error());
        }
        let key = self.aead_key()?;
        let plaintext = key
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                &mut ciphertext,
            )
            .map_err(|_| crypto_error())?;
        let fields = if version == Some("v3") {
            serde_json::from_slice::<CredentialFields>(plaintext).map_err(|_| crypto_error())?
        } else {
            let text = String::from_utf8(plaintext.to_vec()).map_err(|_| crypto_error())?;
            if legacy == Some("token") {
                CredentialFields::from([("token".into(), text)])
            } else if current.provider == "pixiv" {
                input_fields("pixiv", text.into()).map_err(|_| crypto_error())?
            } else {
                parse_cookie_header(&text)
                    .unwrap_or_else(|_| CredentialFields::from([("value".into(), text)]))
            }
        };
        validate_fields(&current.provider, &fields).map_err(|_| crypto_error())?;
        Ok(fields)
    }
    #[cfg(test)]
    fn decrypt(&self, current: &CredentialSummary, stored: &str) -> Result<String, KError> {
        cookie_header(&self.decrypt_fields(current, stored)?).map_err(|_| crypto_error())
    }
    fn aead_key(&self) -> Result<LessSafeKey, KError> {
        UnboundKey::new(&aead::AES_256_GCM, self.key.as_ref())
            .map(LessSafeKey::new)
            .map_err(|_| crypto_error())
    }
}
fn record(
    conn: &rusqlite::Connection,
    owner: i32,
    id: &str,
) -> Result<(CredentialSummary, String), KError> {
    conn.query_row(&format!("SELECT {COLUMNS},encrypted_secret FROM external_credentials WHERE id=?1 AND owner_user_id=?2"),params![id,owner],|r|Ok((summary(r)?,r.get(8)?))).optional().map_err(db_error)?.ok_or_else(||KError::NotFound("Credential not found".into()))
}
fn context(id: &str, owner: i32, provider: &str) -> Vec<u8> {
    serde_json::to_vec(&(id, owner, provider)).expect("credential identity is serializable")
}
fn clear_default(conn: &rusqlite::Connection, owner: i32, provider: &str) -> Result<(), KError> {
    conn.execute("UPDATE external_credentials SET is_default=0,version=version+1 WHERE owner_user_id=?1 AND provider=?2 AND is_default=1",params![owner,provider]).map_err(db_error)?;
    Ok(())
}
fn check_version(c: &CredentialSummary, expected: i64) -> Result<(), KError> {
    if c.version != expected {
        return Err(KError::Conflict(
            "Credential changed; reload and retry".into(),
        ));
    }
    Ok(())
}
fn validate_provider(p: &str) -> Result<(), KError> {
    if p.is_empty()
        || p.len() > 64
        || !p.as_bytes()[0].is_ascii_lowercase()
        || !p
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_' || b == b'-')
    {
        return Err(KError::BadRequest("Invalid provider identifier".into()));
    }
    Ok(())
}
fn validate_name(s: &str) -> Result<String, KError> {
    let s = s.trim();
    if s.is_empty() || s.chars().count() > 100 || s.chars().any(char::is_control) {
        return Err(KError::BadRequest("Invalid credential display name".into()));
    }
    Ok(s.into())
}
fn input_fields(provider: &str, input: CredentialInput) -> Result<CredentialFields, KError> {
    match input {
        CredentialInput::Fields(f) => Ok(f),
        CredentialInput::Text(s) if provider == "pixiv" => {
            if s.contains(';') {
                parse_cookie_header(&s).map_err(|m| KError::BadRequest(m.into()))
            } else {
                let c = PixivSessionCookie::new(s)
                    .map_err(|_| KError::BadRequest("Invalid PHPSESSID cookie".into()))?;
                parse_cookie_header(c.as_header_value()).map_err(|m| KError::BadRequest(m.into()))
            }
        }
        CredentialInput::Text(s) => Ok(CredentialFields::from([("token".into(), s)])),
    }
}
fn validate_fields(provider: &str, fields: &CredentialFields) -> Result<(), KError> {
    let size = fields.iter().map(|(k, v)| k.len() + v.len()).sum::<usize>();
    if fields.is_empty()
        || fields.len() > 100
        || size > 65536
        || fields.iter().any(|(k, v)| {
            k.is_empty()
                || k.len() > 256
                || k.bytes().any(|b| !b.is_ascii_graphic())
                || v.len() > 16384
        })
    {
        return Err(KError::BadRequest(
            "Invalid credential field collection".into(),
        ));
    }
    if provider == "pixiv" {
        cookie_header(fields).map_err(|m| KError::BadRequest(m.into()))?;
        let session = fields
            .get("PHPSESSID")
            .ok_or_else(|| KError::BadRequest("Pixiv requires PHPSESSID".into()))?;
        PixivSessionCookie::new(session.clone())
            .map_err(|_| KError::BadRequest("Invalid PHPSESSID cookie".into()))?;
    }
    Ok(())
}
fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
fn hex_decode(s: &str) -> Result<Vec<u8>, KError> {
    if s.len() % 2 != 0 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(crypto_error());
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|_| crypto_error()))
        .collect()
}
fn crypto_error() -> KError {
    KError::InternalServerError("Could not read or encrypt external credential".into())
}
fn db_error(_: impl std::fmt::Display) -> KError {
    KError::InternalServerError("Credential database operation failed".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;

    const KEY: &str = "test-shared-credential-key";

    fn input(provider: &str, secret: &str) -> CreateCredential {
        CreateCredential {
            provider: provider.into(),
            display_name: "Test account".into(),
            secret: secret.into(),
            make_default: false,
        }
    }

    #[test]
    fn multiple_credentials_are_isolated_by_owner_provider_and_default() {
        let db = TestDatabase::new();
        db.pool.get().unwrap().execute("INSERT INTO users(id,username,password_hash,role) VALUES(2,'other-admin','test',5)",[]).unwrap();
        let store = ExternalCredentialService::new(db.pool.clone(), KEY).unwrap();
        let a = store.create(1, input("pixiv", "first")).unwrap();
        let b = store.create(1, input("pixiv", "second")).unwrap();
        let other_provider = store.create(1, input("example", "session=third")).unwrap();
        let other_owner = store.create(2, input("pixiv", "fourth")).unwrap();
        assert!(a.is_default && other_provider.is_default && other_owner.is_default);
        assert!(!b.is_default);
        assert_eq!(store.list(1, Some("pixiv"), 1, 1).unwrap().total, 2);
        assert_eq!(store.list(1, Some("pixiv"), 2, 1).unwrap().items.len(), 1);
        assert_eq!(store.list(2, None, 1, 25).unwrap().total, 1);
        assert!(matches!(store.get(2, &a.id), Err(KError::NotFound(_))));
        assert_eq!(
            store.secret_for_default(1, "pixiv").unwrap().unwrap(),
            "PHPSESSID=first"
        );
        let b = store.set_default(1, &b.id, b.version).unwrap();
        assert_eq!(
            store.secret_for_default(1, "pixiv").unwrap().unwrap(),
            "PHPSESSID=second"
        );
        assert!(!store.get(1, &a.id).unwrap().is_default);
        // The partial unique index independently enforces at most one default.
        assert!(
            db.pool
                .get()
                .unwrap()
                .execute(
                    "UPDATE external_credentials SET is_default=1 WHERE id=?1",
                    [&a.id]
                )
                .is_err()
        );
        assert!(matches!(
            store.update(
                1,
                &a.id,
                UpdateCredential {
                    expected_version: a.version,
                    display_name: Some("stale".into()),
                    secret: None,
                    remove_fields: vec![]
                }
            ),
            Err(KError::Conflict(_))
        ));
        store.delete(1, &b.id, b.version).unwrap();
        assert!(store.default(1, "pixiv").unwrap().is_none());
        assert!(store.get(1, &a.id).is_ok());
        assert!(store.default(2, "pixiv").unwrap().is_some());
    }

    #[test]
    fn new_envelopes_bind_identity_and_never_serialize_secrets() {
        let db = TestDatabase::new();
        let store = ExternalCredentialService::new(db.pool.clone(), KEY).unwrap();
        let a = store
            .create(1, input("pixiv", "test-private-session"))
            .unwrap();
        let b = store
            .create(1, input("pixiv", "different-session"))
            .unwrap();
        let conn = db.pool.get().unwrap();
        let ciphertext: String = conn
            .query_row(
                "SELECT encrypted_secret FROM external_credentials WHERE id=?1",
                [&a.id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(ciphertext.starts_with("v3:"));
        assert!(!ciphertext.contains("test-private-session"));
        assert!(store.decrypt(&b, &ciphertext).is_err());
        let mut changed_provider = store.get(1, &a.id).unwrap();
        changed_provider.provider = "example".into();
        assert!(store.decrypt(&changed_provider, &ciphertext).is_err());
        let mut changed_owner = store.get(1, &a.id).unwrap();
        changed_owner.owner_user_id = 2;
        assert!(store.decrypt(&changed_owner, &ciphertext).is_err());
        let wrong =
            ExternalCredentialService::new(db.pool.clone(), "different-test-encryption-key")
                .unwrap();
        assert!(wrong.secret_for_default(1, "pixiv").is_err());
        let response = serde_json::to_string(&store.list(1, None, 1, 25).unwrap()).unwrap();
        assert!(!response.contains("test-private-session"));
        assert!(!response.contains("encrypted_secret"));
        assert!(!response.contains("v3:"));
        assert!(store.decrypt(&a, "v3:☃:bad").is_err());
        drop(conn);
        let updated = store
            .update(
                1,
                &a.id,
                UpdateCredential {
                    expected_version: a.version,
                    display_name: Some("New name".into()),
                    secret: Some("replaced".into()),
                    remove_fields: vec![],
                },
            )
            .unwrap();
        assert_eq!(updated.display_name, "New name");
        assert_eq!(
            store.secret_for_default(1, "pixiv").unwrap().unwrap(),
            "PHPSESSID=replaced"
        );
        assert!(matches!(
            store.delete(1, &a.id, a.version),
            Err(KError::Conflict(_))
        ));
    }

    #[test]
    fn failed_mutations_roll_back_default_changes_and_reject_invalid_input() {
        let db = TestDatabase::new();
        let store = ExternalCredentialService::new(db.pool.clone(), KEY).unwrap();
        let first = store.create(1, input("pixiv", "first")).unwrap();
        assert!(
            store
                .create(1, input("pixiv", "PHPSESSID=one\r\nother=two"))
                .is_err()
        );
        assert!(store.create(1, input("Bad.Provider", "secret")).is_err());
        assert!(store.create(1, input("example", "value\nprivate")).is_ok());
        assert!(store.list(1, None, i64::MAX, 100).is_err());
        assert!(store.list(1, None, 0, 25).is_err());
        assert!(store.list(1, None, 1, 101).is_err());
        assert!(ExternalCredentialService::new(db.pool.clone(), "short").is_err());
        let token = input("example", "test-token");
        store.create(1, token).unwrap();
        let conn = db.pool.get().unwrap();
        conn.execute_batch("CREATE TRIGGER reject_new_credential BEFORE INSERT ON external_credentials BEGIN SELECT RAISE(ABORT,'test insertion failure'); END;").unwrap();
        let mut next = input("pixiv", "second");
        next.make_default = true;
        assert!(store.create(1, next).is_err());
        assert_eq!(store.default(1, "pixiv").unwrap().unwrap().id, first.id);
        assert_eq!(store.get(1, &first.id).unwrap().version, first.version);
    }

    #[test]
    fn legacy_database_migrates_ciphertext_and_reopens_without_requiring_cookie_entry() {
        let db = TestDatabase::new();
        let store = ExternalCredentialService::new(db.pool.clone(), KEY).unwrap();
        // Generate the exact pre-0020 v1 format with owner-only associated data.
        let nonce = [7u8; 12];
        let mut ciphertext = b"PHPSESSID=legacy-test-value".to_vec();
        store
            .aead_key()
            .unwrap()
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(1i32.to_be_bytes()),
                &mut ciphertext,
            )
            .unwrap();
        let legacy = format!("v1:{}:{}", hex_encode(&nonce), hex_encode(&ciphertext));
        let item = db.insert_item("preserved", crate::common::file_type::FileType::PNG);
        let path: String;
        {
            let conn = db.pool.get().unwrap();
            path = conn
                .query_row(
                    "SELECT file FROM pragma_database_list WHERE name='main'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            conn.execute_batch(
                "DROP VIEW similarity_snapshot_failures; DROP TRIGGER similarity_ungroup; DROP VIEW similarity_items; DROP TRIGGER similarity_membership; DROP TRIGGER similarity_purge;
            DROP TABLE item_similarity_pairs; DROP TABLE item_fingerprints;
            DELETE FROM config WHERE key='similarity_revision';",
            )
            .unwrap();
            conn.execute_batch("DROP INDEX idx_items_diff_position; ALTER TABLE items DROP COLUMN diff_position; DROP TRIGGER items_set_added_at; DROP INDEX idx_items_added_at; ALTER TABLE items DROP COLUMN added_at; DROP TABLE channel_chat_pacing; DROP INDEX idx_channel_events_visible; ALTER TABLE internal_events DROP COLUMN history_hidden_at; ALTER TABLE jobs DROP COLUMN execution_config; ALTER TABLE tags DROP COLUMN cover_item_id; DROP TABLE external_credentials; CREATE TABLE pixiv_credentials(owner_user_id INTEGER PRIMARY KEY REFERENCES users(id) ON DELETE CASCADE,encrypted_session TEXT NOT NULL,updated_at INTEGER NOT NULL); DELETE FROM schema_migrations WHERE version>=20; DELETE FROM jobs WHERE id='periodic-crawler-0';").unwrap();
            conn.execute_batch(include_str!("../../migrations/0019_subscriptions.sql"))
                .unwrap();
            conn.execute("INSERT INTO pixiv_credentials VALUES(1,?1,123)", [&legacy])
                .unwrap();
            conn.execute("INSERT INTO intakes(owner_user_id,provider,source_key,source_url,status,created_at,updated_at) VALUES(1,'pixiv','test-work','https://www.pixiv.net/artworks/1','staged',1,1)",[]).unwrap();
        }
        crate::db::init_db(&path).unwrap();
        crate::db::init_db(&path).unwrap();
        let conn = db.pool.get().unwrap();
        let count: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM sqlite_master WHERE name='pixiv_credentials'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 0);
        let preserved:(String,i64,i64)=conn.query_row("SELECT encrypted_secret,created_at,updated_at FROM external_credentials WHERE id='legacy-pixiv-1'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();
        assert_eq!(preserved, (format!("legacy-cookie:{legacy}"), 123, 123));
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM items WHERE id=?1", [item], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            1
        );
        assert_eq!(
            conn.query_row(
                "SELECT status FROM intakes WHERE source_key='test-work'",
                [],
                |r| r.get::<_, String>(0)
            )
            .unwrap(),
            "staged"
        );
        assert_eq!(store.list(1, None, 1, 25).unwrap().total, 1);
        let legacy_id = "legacy-pixiv-1";
        let (credential, cookie) = store.secret_by_id(1, legacy_id).unwrap();
        assert_eq!(cookie, "PHPSESSID=legacy-test-value");
        let updated = store
            .update(
                1,
                legacy_id,
                UpdateCredential {
                    expected_version: credential.version,
                    display_name: None,
                    secret: Some(CredentialInput::Fields(CredentialFields::from([(
                        "PHPSESSID".into(),
                        "new-test-value".into(),
                    )]))),
                    remove_fields: vec![],
                },
            )
            .unwrap();
        let stored: String = conn
            .query_row(
                "SELECT encrypted_secret FROM external_credentials WHERE id='legacy-pixiv-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(stored.starts_with("v3:"));
        assert_eq!(updated.id, legacy_id);
    }

    #[test]
    fn concurrent_creates_preserve_all_accounts_and_one_default() {
        let db = TestDatabase::new();
        let store = ExternalCredentialService::new(db.pool.clone(), KEY).unwrap();
        std::thread::scope(|scope| {
            let a = scope.spawn(|| store.create(1, input("pixiv", "first")).unwrap());
            let b = scope.spawn(|| store.create(1, input("pixiv", "second")).unwrap());
            a.join().unwrap();
            b.join().unwrap();
        });
        let rows = store.list(1, None, 1, 25).unwrap();
        assert_eq!(rows.total, 2);
        assert_eq!(rows.items.iter().filter(|c| c.is_default).count(), 1);
    }

    #[test]
    fn field_patches_keep_hidden_values_and_send_all_pixiv_cookies_together() {
        let db = TestDatabase::new();
        let store = ExternalCredentialService::new(db.pool.clone(), KEY).unwrap();
        let fields = CredentialFields::from([
            ("PHPSESSID".into(), "session-test".into()),
            ("device_token".into(), "a=b==".into()),
            ("empty".into(), "".into()),
        ]);
        let record = store
            .create(
                1,
                CreateCredential {
                    provider: "pixiv".into(),
                    display_name: "Bundle".into(),
                    secret: CredentialInput::Fields(fields),
                    make_default: false,
                },
            )
            .unwrap();
        assert_eq!(
            record.field_names,
            vec!["PHPSESSID", "device_token", "empty"]
        );
        let record = store
            .update(
                1,
                &record.id,
                UpdateCredential {
                    expected_version: record.version,
                    display_name: None,
                    secret: Some(CredentialInput::Fields(CredentialFields::from([(
                        "device_token".into(),
                        "replaced".into(),
                    )]))),
                    remove_fields: vec!["empty".into()],
                },
            )
            .unwrap();
        assert_eq!(
            store.secret_for_default(1, "pixiv").unwrap().unwrap(),
            "PHPSESSID=session-test; device_token=replaced"
        );
        let record = store
            .update(
                1,
                &record.id,
                UpdateCredential {
                    expected_version: record.version,
                    display_name: None,
                    secret: Some(CredentialInput::Fields(CredentialFields::from([(
                        "PHPSESSID".into(),
                        "updated-session".into(),
                    )]))),
                    remove_fields: vec![],
                },
            )
            .unwrap();
        assert_eq!(
            store.secret_by_id(1, &record.id).unwrap().1,
            "PHPSESSID=updated-session; device_token=replaced"
        );
        assert!(
            store
                .update(
                    1,
                    &record.id,
                    UpdateCredential {
                        expected_version: record.version,
                        display_name: None,
                        secret: None,
                        remove_fields: vec!["PHPSESSID".into()]
                    }
                )
                .is_err()
        );
        assert_eq!(store.get(1, &record.id).unwrap().version, record.version);
        let response = serde_json::to_string(&store.list(1, None, 1, 25).unwrap()).unwrap();
        assert!(!response.contains("updated-session"));
        assert!(!response.contains("replaced"));
        assert!(!response.contains("credential_type"));
    }

    #[test]
    fn previous_multi_account_schema_keeps_v2_cookie_and_token_secrets_readable() {
        let db = TestDatabase::new();
        let store = ExternalCredentialService::new(db.pool.clone(), KEY).unwrap();
        let path: String;
        {
            let conn = db.pool.get().unwrap();
            path = conn
                .query_row(
                    "SELECT file FROM pragma_database_list WHERE name='main'",
                    [],
                    |r| r.get(0),
                )
                .unwrap();
            conn.execute_batch("DROP INDEX idx_channel_events_visible; ALTER TABLE internal_events DROP COLUMN history_hidden_at; ALTER TABLE jobs DROP COLUMN execution_config; DROP TABLE external_credentials; CREATE TABLE pixiv_credentials(owner_user_id INTEGER PRIMARY KEY,encrypted_session TEXT NOT NULL,updated_at INTEGER NOT NULL);").unwrap();
            conn.execute_batch(include_str!(
                "../../migrations/0020_external_credentials.sql"
            ))
            .unwrap();
            conn.execute("DELETE FROM schema_migrations WHERE version=21", [])
                .unwrap();
            for (id, provider, kind, value) in [
                ("old-cookie", "pixiv", "cookie", "PHPSESSID=old-value"),
                ("old-token", "example", "token", "old-token-value"),
            ] {
                let nonce = [8u8; 12];
                let mut bytes = value.as_bytes().to_vec();
                let aad = serde_json::to_vec(&(id, 1i32, provider, kind)).unwrap();
                store
                    .aead_key()
                    .unwrap()
                    .seal_in_place_append_tag(
                        Nonce::assume_unique_for_key(nonce),
                        Aad::from(aad),
                        &mut bytes,
                    )
                    .unwrap();
                let secret = format!("v2:{}:{}", hex_encode(&nonce), hex_encode(&bytes));
                conn.execute("INSERT INTO external_credentials(id,owner_user_id,provider,credential_type,display_name,encrypted_secret,is_default,created_at,updated_at) VALUES(?1,1,?2,?3,'Test',?4,1,123,123)",params![id,provider,kind,secret]).unwrap();
            }
        }
        crate::db::init_db(&path).unwrap();
        crate::db::init_db(&path).unwrap();
        assert_eq!(
            store.get(1, "old-cookie").unwrap().field_names,
            vec!["PHPSESSID"]
        );
        assert_eq!(
            store.get(1, "old-token").unwrap().field_names,
            vec!["token"]
        );
        assert_eq!(
            store.secret_for_default(1, "pixiv").unwrap().unwrap(),
            "PHPSESSID=old-value"
        );
        let conn = db.pool.get().unwrap();
        let (meta, secret) = record(&conn, 1, "old-token").unwrap();
        assert_eq!(
            store.decrypt_fields(&meta, &secret).unwrap()["token"],
            "old-token-value"
        );
        assert_eq!(conn.query_row("SELECT COUNT(*) FROM pragma_table_info('external_credentials') WHERE name='credential_type'",[],|r|r.get::<_,i64>(0)).unwrap(),0);
    }
}
