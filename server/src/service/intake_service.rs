use crate::common::response::KError;
use crate::db::DbPool;
use crate::service::item_service::ItemService;
use chrono::Utc;
#[cfg(test)]
use rusqlite::params_from_iter;
use rusqlite::{OptionalExtension, Row, TransactionBehavior, params, types::Type};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fs::{self, File};
use std::io::Read;
use std::path::Path;
use uuid::Uuid;

const MAX_MEDIA: usize = 500;
const MAX_MEDIA_JSON: usize = 2 * 1024 * 1024;
const MAX_ATTEMPTS: i32 = 3;
const MAX_MANUAL_LINKS: usize = 1000;

fn db_error(error: impl std::fmt::Display) -> KError {
    KError::InternalServerError(format!("Intake database error: {error}"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntakeMedia {
    pub media_index: usize,
    pub original_url: String,
    pub status: String,
    pub staging_path: Option<String>,
    pub content_hash: Option<String>,
    pub file_size: Option<i64>,
    pub mime_type: Option<String>,
    pub width: Option<i64>,
    pub height: Option<i64>,
    pub attempt_count: i32,
    pub next_retry_at: Option<i64>,
    pub error: Option<String>,
    pub selected: Option<bool>,
    pub item_id: Option<i64>,
}

impl IntakeMedia {
    pub fn queued(media_index: usize, original_url: String) -> Self {
        Self {
            media_index,
            original_url,
            status: "queued".into(),
            staging_path: None,
            content_hash: None,
            file_size: None,
            mime_type: None,
            width: None,
            height: None,
            attempt_count: 0,
            next_retry_at: None,
            error: None,
            selected: None,
            item_id: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct IntakeRecord {
    pub id: i64,
    pub owner_user_id: i32,
    pub provider: String,
    pub source_key: String,
    pub source_url: String,
    pub origin_job_id: Option<String>,
    pub origin_key: Option<String>,
    pub source_published_at: Option<i64>,
    pub source_not_before_at: Option<i64>,
    pub metadata: Value,
    pub media_count: Option<usize>,
    pub media: Vec<IntakeMedia>,
    pub review_decision: Option<String>,
    pub import_options: Value,
    pub reviewed_by: Option<i32>,
    pub reviewed_at: Option<i64>,
    pub status: String,
    pub attempt_count: i32,
    pub next_retry_at: Option<i64>,
    pub error: Option<String>,
    pub state_version: i64,
    pub created_at: i64,
    pub updated_at: i64,
    pub fetched_at: Option<i64>,
    pub author_name: Option<String>,
    pub history_hidden: bool,
    pub blocked_reason: Option<String>,
}

impl IntakeRecord {
    fn from_row(row: &Row<'_>) -> rusqlite::Result<Self> {
        let metadata: String = row.get(9)?;
        let media: String = row.get(11)?;
        let options: String = row.get(13)?;
        let media: Vec<IntakeMedia> = serde_json::from_str(&media).map_err(|error| {
            rusqlite::Error::FromSqlConversionFailure(11, Type::Text, Box::new(error))
        })?;
        if media.len() > MAX_MEDIA
            || media
                .iter()
                .enumerate()
                .any(|(index, entry)| entry.media_index != index)
        {
            return Err(rusqlite::Error::InvalidQuery);
        }
        Ok(Self {
            id: row.get(0)?,
            owner_user_id: row.get(1)?,
            provider: row.get(2)?,
            source_key: row.get(3)?,
            source_url: row.get(4)?,
            origin_job_id: row.get(5)?,
            origin_key: row.get(6)?,
            source_published_at: row.get(7)?,
            source_not_before_at: row.get(8)?,
            metadata: serde_json::from_str(&metadata).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(9, Type::Text, Box::new(error))
            })?,
            media_count: row.get::<_, Option<i64>>(10)?.map(|value| value as usize),
            media,
            review_decision: row.get(12)?,
            import_options: serde_json::from_str(&options).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(13, Type::Text, Box::new(error))
            })?,
            reviewed_by: row.get(14)?,
            reviewed_at: row.get(15)?,
            status: row.get(16)?,
            attempt_count: row.get(17)?,
            next_retry_at: row.get(18)?,
            error: row.get(19)?,
            state_version: row.get(20)?,
            created_at: row.get(21)?,
            updated_at: row.get(22)?,
            fetched_at: row.get(23)?,
            author_name: row.get(24)?,
            blocked_reason: row.get(25)?,
            history_hidden: row.get(26)?,
        })
    }
}

const SELECT_INTAKE: &str = "SELECT id, owner_user_id, provider, source_key, source_url, origin_job_id, origin_key, source_published_at, source_not_before_at, metadata_json, media_count, media_json, review_decision, import_options_json, reviewed_by, reviewed_at, status, attempt_count, next_retry_at, error, state_version, created_at, updated_at, fetched_at,
    json_extract(metadata_json,'$.author_name'),
    CASE WHEN status IN ('queued','retrying') THEN CASE
    WHEN provider IN ('x','bilibili') AND origin_key = 'manual' THEN NULL
    WHEN json_extract(metadata_json,'$.credential_id') IS NULL THEN '未绑定来源凭据，无法下载'
    WHEN NOT EXISTS(SELECT 1 FROM external_credentials c WHERE c.id=json_extract(intakes.metadata_json,'$.credential_id') AND c.owner_user_id=intakes.owner_user_id AND c.provider=intakes.provider) THEN '来源凭据已删除，无法下载'
    WHEN EXISTS(SELECT 1 FROM external_credentials c WHERE c.id=json_extract(intakes.metadata_json,'$.credential_id') AND c.owner_user_id=intakes.owner_user_id AND c.provider=intakes.provider AND json_extract(intakes.metadata_json,'$.credential_account_key') IS NOT NULL AND json_extract(intakes.metadata_json,'$.credential_account_key')<>json_extract(c.sync_state_json,'$.account_key')) THEN '候选所属账号与当前凭据不一致，无法下载'
    ELSE (SELECT CASE json_extract(c.sync_state_json,'$.blocked') WHEN 'authentication' THEN '需要更新来源凭据' WHEN 'account_changed' THEN '来源账号已变化，需要确认同步基线' END FROM external_credentials c WHERE c.id=json_extract(intakes.metadata_json,'$.credential_id') AND c.owner_user_id=intakes.owner_user_id AND c.provider=intakes.provider) END END,
    history_hidden_at IS NOT NULL FROM intakes";

#[derive(Debug, Serialize)]
pub struct IntakePage {
    pub items: Vec<IntakeRecord>,
    pub page: u32,
    pub page_size: u32,
    pub total: i64,
}

struct ManualSource {
    provider: &'static str,
    key: String,
    url: String,
}

fn manual_source(input: &str) -> Result<ManualSource, KError> {
    let invalid = || KError::BadRequest("请输入有效的 Pixiv 作品、X 帖子或 B 站链接".into());
    if input.len() > 2048 {
        return Err(invalid());
    }
    let input = input.trim();
    let url = reqwest::Url::parse(input)
        .or_else(|_| {
            reqwest::Url::parse(&format!(
                "https://{}",
                input.strip_prefix("//").unwrap_or(input)
            ))
        })
        .map_err(|_| invalid())?;
    if !url.username().is_empty() || url.password().is_some() || url.port().is_some() {
        return Err(invalid());
    }
    let (provider, (key, url)) =
        match url.host_str() {
            Some("www.pixiv.net" | "pixiv.net") if url.scheme() == "https" => {
                ("pixiv", manual_pixiv_source(&url).ok_or_else(invalid)?)
            }
            Some(
                "x.com" | "www.x.com" | "twitter.com" | "www.twitter.com" | "mobile.twitter.com",
            ) if url.scheme() == "https" => (
                "x",
                crate::crawler::x::manual_source(&url).ok_or_else(invalid)?,
            ),
            Some(
                "t.bilibili.com" | "www.bilibili.com" | "bilibili.com" | "i0.hdslb.com"
                | "i1.hdslb.com" | "i2.hdslb.com" | "album.biliimg.com",
            ) => (
                "bilibili",
                crate::crawler::bilibili::manual_source(&url).ok_or_else(invalid)?,
            ),
            _ => return Err(invalid()),
        };
    Ok(ManualSource { provider, key, url })
}

fn manual_pixiv_source(url: &reqwest::Url) -> Option<(String, String)> {
    let parts: Vec<_> = url.path_segments()?.filter(|s| !s.is_empty()).collect();
    let id = match parts.as_slice() {
        ["artworks", id] => *id,
        [locale, "artworks", id]
            if locale.len() == 2 && locale.bytes().all(|c| c.is_ascii_alphabetic()) =>
        {
            *id
        }
        _ => return None,
    };
    if id.is_empty() || id.len() > 32 || !id.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let id = id.trim_start_matches('0');
    if id.is_empty() {
        return None;
    }
    Some((id.into(), format!("https://www.pixiv.net/artworks/{id}")))
}

const HISTORY_FILTER: &str = "owner_user_id = ?1 AND history_hidden_at IS NULL
    AND (?2 IS NULL OR status = ?2)
    AND (?3 = '' OR instr(lower(source_key), lower(?3)) > 0
        OR instr(lower(source_url), lower(?3)) > 0
        OR instr(lower(COALESCE(json_extract(metadata_json, '$.title'), '')), lower(?3)) > 0)
    AND (?4 = '' OR (provider = 'pixiv' AND COALESCE(NULLIF(json_extract(metadata_json, '$.author_key'), ''), NULLIF(json_extract(metadata_json, '$.expected_author_key'), '')) = ?4))
    AND (?5 = '' OR instr(lower(COALESCE(json_extract(metadata_json, '$.author_name'), '')), lower(?5)) > 0
        OR instr(lower(COALESCE(NULLIF(json_extract(metadata_json, '$.author_key'), ''), json_extract(metadata_json, '$.expected_author_key'), '')), lower(?5)) > 0)";

#[derive(Debug, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct IntakeHistoryFilter {
    pub provider: Option<String>,
    pub status: Option<String>,
    pub q: Option<String>,
    pub artist_id: Option<String>,
    pub artist: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum IntakeHistorySelection {
    Ids {
        ids: Vec<i64>,
    },
    Filter {
        filter: IntakeHistoryFilter,
        #[serde(default)]
        excluded_ids: Vec<i64>,
    },
}

#[derive(Debug, Serialize)]
pub struct IntakeBatchFailure {
    pub id: i64,
    pub error: String,
}
#[derive(Debug, Default, Serialize)]
pub struct IntakeBatchResult {
    pub matched_count: usize,
    pub success_count: usize,
    pub skipped_count: usize,
    pub failures: Vec<IntakeBatchFailure>,
}

#[derive(Clone)]
pub struct IntakeService {
    db: DbPool,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "status", rename_all = "snake_case")]
pub enum ManualIntakeOutcome {
    Added { id: i64 },
    Existing { id: i64, intake_status: String },
    Duplicate,
    Invalid,
}

impl IntakeService {
    pub fn new(db: DbPool) -> Self {
        Self { db }
    }

    pub fn enqueue_manual(
        &self,
        owner: i32,
        url: &str,
        credential_id: &str,
    ) -> Result<IntakeRecord, KError> {
        let source = manual_source(url)?;
        let outcomes = self.enqueue_manual_sources(owner, vec![Ok(source)], credential_id)?;
        match outcomes.into_iter().next() {
            Some(ManualIntakeOutcome::Added { id }) => self.get(owner, id),
            Some(ManualIntakeOutcome::Existing { .. }) => Err(KError::Conflict(
                "该作品已在收集记录中，包括已隐藏的记录".into(),
            )),
            _ => Err(KError::InternalServerError(
                "Unexpected manual intake outcome".into(),
            )),
        }
    }

    pub fn enqueue_manual_batch(
        &self,
        owner: i32,
        urls: &[String],
        credential_id: &str,
    ) -> Result<Vec<ManualIntakeOutcome>, KError> {
        if urls.is_empty() || urls.len() > MAX_MANUAL_LINKS {
            return Err(KError::BadRequest(format!(
                "每批需提交 1 至 {MAX_MANUAL_LINKS} 个作品链接"
            )));
        }
        let sources = urls.iter().map(|url| manual_source(url)).collect();
        self.enqueue_manual_sources(owner, sources, credential_id)
    }

    fn enqueue_manual_sources(
        &self,
        owner: i32,
        sources: Vec<Result<ManualSource, KError>>,
        credential_id: &str,
    ) -> Result<Vec<ManualIntakeOutcome>, KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let pixiv_metadata = if sources.iter().any(|source| {
            source
                .as_ref()
                .is_ok_and(|source| source.provider == "pixiv")
        }) {
            let account: Option<Option<String>> = tx.query_row(
                "SELECT json_extract(sync_state_json,'$.account_key') FROM external_credentials WHERE id=?1 AND owner_user_id=?2 AND provider='pixiv'",
                params![credential_id, owner], |row| row.get(0),
            ).optional().map_err(db_error)?;
            let account =
                account.ok_or_else(|| KError::BadRequest("请选择自己的 Pixiv 平台凭据".into()))?;
            json!({"credential_id": credential_id, "credential_account_key": account}).to_string()
        } else {
            String::new()
        };
        let now = Utc::now().timestamp();
        let mut outcomes = Vec::with_capacity(sources.len());
        let mut seen = BTreeSet::new();
        {
            let mut insert = tx.prepare(
                "INSERT INTO intakes(owner_user_id,provider,source_key,source_url,origin_key,metadata_json,status,created_at,updated_at)
                 VALUES(?1,?2,?3,?4,'manual',?5,'queued',?6,?6)
                 ON CONFLICT(owner_user_id,provider,source_key) DO NOTHING",
            ).map_err(db_error)?;
            for source in sources {
                let Ok(ManualSource { provider, key, url }) = source else {
                    outcomes.push(ManualIntakeOutcome::Invalid);
                    continue;
                };
                if !seen.insert((provider, key.clone())) {
                    outcomes.push(ManualIntakeOutcome::Duplicate);
                    continue;
                }
                let metadata = if provider == "pixiv" {
                    &pixiv_metadata
                } else {
                    "{}"
                };
                let inserted = insert
                    .execute(params![owner, provider, key, url, metadata, now])
                    .map_err(db_error)?;
                outcomes.push(if inserted == 0 {
                    let (id, intake_status) = tx.query_row(
                        "SELECT id, status FROM intakes WHERE owner_user_id=?1 AND provider=?2 AND source_key=?3",
                        params![owner, provider, key], |row| Ok((row.get(0)?, row.get(1)?)),
                    ).map_err(db_error)?;
                    ManualIntakeOutcome::Existing { id, intake_status }
                } else {
                    ManualIntakeOutcome::Added {
                        id: tx.last_insert_rowid(),
                    }
                });
            }
        }
        tx.commit().map_err(db_error)?;
        Ok(outcomes)
    }

    pub fn bind_manual_account(
        &self,
        id: i64,
        credential_id: &str,
        credential_version: i64,
        account: &str,
    ) -> Result<bool, KError> {
        let conn = self.db.get().map_err(db_error)?;
        let changed = conn.execute("UPDATE intakes SET metadata_json=json_set(metadata_json,'$.credential_account_key',?1), state_version=state_version+1 WHERE id=?2 AND origin_key='manual' AND json_extract(metadata_json,'$.credential_account_key') IS NULL AND EXISTS (SELECT 1 FROM external_credentials c WHERE c.id=?3 AND c.id=json_extract(intakes.metadata_json,'$.credential_id') AND c.owner_user_id=intakes.owner_user_id AND c.provider=intakes.provider AND c.version=?4 AND json_extract(c.sync_state_json,'$.account_key')=?1 AND COALESCE(json_extract(c.sync_state_json,'$.verify_required'),0)=0 AND COALESCE(json_extract(c.sync_state_json,'$.blocked'),'')='')", params![account,id,credential_id,credential_version]).map_err(db_error)?;
        Ok(changed == 1)
    }

    #[cfg(test)]
    pub fn list_page(
        &self,
        owner: i32,
        page: u32,
        page_size: u32,
        status: Option<&str>,
        q: Option<&str>,
        artist_id: Option<&str>,
    ) -> Result<IntakePage, KError> {
        self.list_page_filtered(owner, page, page_size, status, q, artist_id, None, None)
    }
    pub fn list_page_filtered(
        &self,
        owner: i32,
        page: u32,
        page_size: u32,
        status: Option<&str>,
        q: Option<&str>,
        artist_id: Option<&str>,
        provider: Option<&str>,
        artist: Option<&str>,
    ) -> Result<IntakePage, KError> {
        let page = page.max(1);
        let page_size = page_size.clamp(1, 100);
        let q = q.unwrap_or("").trim();
        let artist_id = artist_id.unwrap_or("").trim();
        let artist = artist.unwrap_or("").trim();
        if q.chars().count() > 200 || artist_id.len() > 32 || artist.chars().count() > 200 {
            return Err(KError::BadRequest("Intake search is too long".into()));
        }
        let conn = self.db.get().map_err(db_error)?;
        let filter = format!("{HISTORY_FILTER} AND (?6 IS NULL OR provider=?6)");
        let total = conn
            .query_row(
                &format!("SELECT COUNT(*) FROM intakes WHERE {filter}"),
                params![owner, status, q, artist_id, artist, provider],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        let order = if status == Some("staged") {
            "COALESCE(fetched_at, updated_at) ASC, id ASC"
        } else {
            "id DESC"
        };
        let mut stmt = conn
            .prepare(&format!(
                "{SELECT_INTAKE} WHERE {filter} ORDER BY {order} LIMIT ?7 OFFSET ?8"
            ))
            .map_err(db_error)?;
        let items = stmt
            .query_map(
                params![
                    owner,
                    status,
                    q,
                    artist_id,
                    artist,
                    provider,
                    page_size,
                    (page - 1) as i64 * page_size as i64
                ],
                IntakeRecord::from_row,
            )
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;
        Ok(IntakePage {
            items,
            page,
            page_size,
            total,
        })
    }

    pub fn get(&self, owner: i32, id: i64) -> Result<IntakeRecord, KError> {
        let conn = self.db.get().map_err(db_error)?;
        conn.query_row(
            &format!("{SELECT_INTAKE} WHERE owner_user_id = ?1 AND id = ?2"),
            params![owner, id],
            IntakeRecord::from_row,
        )
        .optional()
        .map_err(db_error)?
        .ok_or_else(|| KError::NotFound("Intake not found".into()))
    }

    pub fn get_any(&self, id: i64) -> Result<IntakeRecord, KError> {
        let conn = self.db.get().map_err(db_error)?;
        conn.query_row(
            &format!("{SELECT_INTAKE} WHERE id = ?1"),
            [id],
            IntakeRecord::from_row,
        )
        .optional()
        .map_err(db_error)?
        .ok_or_else(|| KError::NotFound("Intake not found".into()))
    }

    pub fn due_records(
        &self,
        last_owner: i32,
        providers_in_backoff: &[&str],
    ) -> Result<Vec<IntakeRecord>, KError> {
        let conn = self.db.get().map_err(db_error)?;
        // Exclude blocked remote candidates before limiting the window. Local
        // approval recovery and accounts awaiting verification remain eligible.
        let mut stmt = conn.prepare(&format!("{SELECT_INTAKE}
            WHERE status IN ('queued','retrying','approved') AND history_hidden_at IS NULL
              AND (next_retry_at IS NULL OR next_retry_at<=?1)
              AND (status='approved' OR provider NOT IN (SELECT value FROM json_each(?3)))
              AND (status='approved' OR (provider IN ('x','bilibili') AND origin_key='manual') OR EXISTS(
                SELECT 1 FROM external_credentials c
                WHERE c.id=json_extract(intakes.metadata_json,'$.credential_id')
                  AND c.owner_user_id=intakes.owner_user_id AND c.provider=intakes.provider
                  AND COALESCE(json_extract(c.sync_state_json,'$.blocked'),'')=''
                  AND (json_extract(intakes.metadata_json,'$.credential_account_key') IS NULL
                    OR json_extract(c.sync_state_json,'$.account_key') IS NULL
                    OR COALESCE(json_extract(c.sync_state_json,'$.verify_required'),0) <> 0
                    OR json_extract(intakes.metadata_json,'$.credential_account_key') = json_extract(c.sync_state_json,'$.account_key'))
              ))
            ORDER BY CASE WHEN owner_user_id>?2 THEN 0 ELSE 1 END,
              ROW_NUMBER() OVER(PARTITION BY owner_user_id ORDER BY id),owner_user_id,id LIMIT 100")).map_err(db_error)?;
        let rows = stmt
            .query_map(
                params![
                    Utc::now().timestamp(),
                    last_owner,
                    json!(providers_in_backoff).to_string()
                ],
                IntakeRecord::from_row,
            )
            .map_err(db_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(db_error)?;
        Ok(rows)
    }
    pub fn release_claim(&self, id: i64, version: i64) -> Result<(), KError> {
        let conn = self.db.get().map_err(db_error)?;
        conn.execute("UPDATE intakes SET status='retrying',state_version=state_version+1 WHERE id=?1 AND state_version=?2 AND status IN ('resolving','downloading')",params![id,version]).map_err(db_error)?;
        Ok(())
    }
    #[cfg(test)]
    pub fn claim_next(&self) -> Result<Option<IntakeRecord>, KError> {
        self.claim_next_excluding(&[])
    }

    #[cfg(test)]
    pub fn claim_next_excluding(
        &self,
        excluded_ids: &[i64],
    ) -> Result<Option<IntakeRecord>, KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let now = Utc::now().timestamp();
        let placeholders = (2..excluded_ids.len() + 2)
            .map(|index| format!("?{index}"))
            .collect::<Vec<_>>()
            .join(",");
        let exclude_clause = if excluded_ids.is_empty() {
            String::new()
        } else {
            format!(" AND id NOT IN ({placeholders})")
        };
        let mut args = Vec::with_capacity(excluded_ids.len() + 1);
        args.push(now);
        args.extend_from_slice(excluded_ids);
        let candidate = tx.query_row(
            &format!("{SELECT_INTAKE} WHERE status IN ('queued', 'retrying', 'approved') AND (next_retry_at IS NULL OR next_retry_at <= ?1){exclude_clause} ORDER BY CASE WHEN status = 'approved' THEN 0 ELSE 1 END, id LIMIT 1"),
            params_from_iter(args.iter()), IntakeRecord::from_row).optional().map_err(db_error)?;
        let Some(work) = candidate else {
            return Ok(None);
        };
        let work = Self::claim_record(&tx, work, now)?;
        tx.commit().map_err(db_error)?;
        Ok(work)
    }

    pub fn claim_id_if_due(&self, id: i64) -> Result<Option<IntakeRecord>, KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let now = Utc::now().timestamp();
        let candidate = tx.query_row(
            &format!("{SELECT_INTAKE} WHERE id = ?1 AND status IN ('queued', 'retrying', 'approved') AND (next_retry_at IS NULL OR next_retry_at <= ?2)"),
            params![id, now], IntakeRecord::from_row).optional().map_err(db_error)?;
        let Some(work) = candidate else {
            return Ok(None);
        };
        let work = Self::claim_record(&tx, work, now)?;
        tx.commit().map_err(db_error)?;
        Ok(work)
    }

    fn claim_record(
        tx: &rusqlite::Transaction<'_>,
        mut work: IntakeRecord,
        now: i64,
    ) -> Result<Option<IntakeRecord>, KError> {
        work.status = if work.review_decision.as_deref() == Some("approved") {
            if work
                .media
                .iter()
                .any(|media| media.selected == Some(true) && media.status != "staged")
            {
                "downloading".into()
            } else {
                "importing".into()
            }
        } else if work.media_count.is_none() {
            "resolving".into()
        } else {
            "downloading".into()
        };
        let changed = tx.execute(
            "UPDATE intakes SET status = ?1, next_retry_at = NULL, state_version = state_version + 1, updated_at = ?2 WHERE id = ?3 AND state_version = ?4",
            params![work.status, now, work.id, work.state_version]).map_err(db_error)?;
        if changed != 1 {
            return Ok(None);
        }
        work.state_version += 1;
        Ok(Some(work))
    }

    #[cfg(test)]
    pub fn next_scheduled_at(&self) -> Result<Option<i64>, KError> {
        let conn = self.db.get().map_err(db_error)?;
        conn.query_row(
            "SELECT MIN(COALESCE(next_retry_at, 0)) FROM intakes WHERE status IN ('queued', 'retrying', 'approved')",
            [],
            |row| row.get(0),
        ).map_err(db_error)
    }

    #[cfg(test)]
    pub fn resolved(
        &self,
        id: i64,
        published_at: i64,
        metadata: Value,
        urls: Vec<String>,
    ) -> Result<(), KError> {
        self.resolved_guarded(id, Some(published_at), metadata, urls, None)
    }
    pub fn resolved_guarded(
        &self,
        id: i64,
        published_at: Option<i64>,
        metadata: Value,
        urls: Vec<String>,
        guard: Option<&IntakeGuard>,
    ) -> Result<(), KError> {
        if urls.is_empty() || urls.len() > MAX_MEDIA || !metadata.is_object() {
            return Err(KError::BadRequest("Invalid source media list".into()));
        }
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if let Some(g) = guard {
            g.check(&tx, id)?;
        }
        let record = tx
            .query_row(
                &format!("{SELECT_INTAKE} WHERE id = ?1"),
                [id],
                IntakeRecord::from_row,
            )
            .map_err(db_error)?;
        if record.status != "resolving" {
            return Err(KError::Conflict("Intake state changed".into()));
        }
        let now = Utc::now().timestamp();
        if let Some(start) = record.source_not_before_at
            && published_at
                .ok_or_else(|| KError::BadRequest("Source publish time is missing".into()))?
                < start
        {
            tx.execute("UPDATE intakes SET source_published_at = ?1, metadata_json = ?2, status = 'before_start', history_hidden_at = ?3, state_version = state_version + 1, updated_at = ?3 WHERE id = ?4",
                params![published_at, metadata.to_string(), now, id]).map_err(db_error)?;
        } else {
            let media: Vec<_> = urls
                .into_iter()
                .enumerate()
                .map(|(index, url)| IntakeMedia::queued(index, url))
                .collect();
            let media_json = serde_json::to_string(&media)?;
            if media_json.len() > MAX_MEDIA_JSON {
                return Err(KError::BadRequest("Source media list is too large".into()));
            }
            tx.execute(
                "UPDATE intakes SET source_published_at = ?1, metadata_json = ?2, media_count = ?3, media_json = ?4, status = 'retrying', next_retry_at = ?5, state_version = state_version + 1, updated_at = ?5 WHERE id = ?6",
                params![published_at, { let mut merged=record.metadata.clone(); merged.as_object_mut().unwrap().extend(metadata.as_object().unwrap().clone()); merged.to_string() }, media.len() as i64, media_json, now, id]).map_err(db_error)?;
        }
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    #[cfg(test)]
    pub fn media_staged(
        &self,
        id: i64,
        index: usize,
        path: &str,
        hash: &str,
        size: i64,
        mime: &str,
    ) -> Result<(), KError> {
        self.media_staged_guarded(id, index, path, hash, size, mime, None)
    }
    pub fn media_staged_guarded(
        &self,
        id: i64,
        index: usize,
        path: &str,
        hash: &str,
        size: i64,
        mime: &str,
        guard: Option<&IntakeGuard>,
    ) -> Result<(), KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if let Some(g) = guard {
            g.check(&tx, id)?;
        }
        let mut record = tx
            .query_row(
                &format!("{SELECT_INTAKE} WHERE id = ?1"),
                [id],
                IntakeRecord::from_row,
            )
            .map_err(db_error)?;
        if record.status != "downloading" {
            return Err(KError::Conflict("Intake state changed".into()));
        }
        let media = record
            .media
            .get_mut(index)
            .ok_or_else(|| KError::BadRequest("Media index not found".into()))?;
        media.status = "staged".into();
        media.staging_path = Some(path.into());
        media.content_hash = Some(hash.into());
        media.file_size = Some(size);
        media.mime_type = Some(mime.into());
        media.next_retry_at = None;
        media.error = None;
        let complete = record
            .media
            .iter()
            .all(|media| media.status == "staged" || media.status == "skipped");
        let next_status = if complete && record.review_decision.as_deref() == Some("approved") {
            "approved"
        } else if complete {
            "staged"
        } else {
            "retrying"
        };
        let now = Utc::now().timestamp();
        tx.execute(
            "UPDATE intakes SET media_json = ?1, status = ?2, next_retry_at = ?3, error = NULL, state_version = state_version + 1, updated_at = ?4, fetched_at = CASE WHEN ?6 THEN ?4 ELSE fetched_at END WHERE id = ?5",
            params![serde_json::to_string(&record.media)?, next_status, if complete { None } else { Some(now) }, now, id, complete]).map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn defer_until(&self, id: i64, at: i64) -> Result<(), KError> {
        let conn = self.db.get().map_err(db_error)?;
        conn.execute("UPDATE intakes SET status = 'retrying', next_retry_at = ?1, state_version = state_version + 1, updated_at = ?2 WHERE id = ?3 AND status = 'downloading'",
            params![at, Utc::now().timestamp(), id]).map_err(db_error)?;
        Ok(())
    }

    #[cfg(test)]
    pub fn mark_failed(
        &self,
        id: i64,
        media_index: Option<usize>,
        error: &str,
    ) -> Result<(), KError> {
        self.mark_failed_guarded(id, media_index, error, false, None)
    }
    pub fn mark_failed_guarded(
        &self,
        id: i64,
        media_index: Option<usize>,
        error: &str,
        terminal_error: bool,
        guard: Option<&IntakeGuard>,
    ) -> Result<(), KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        if let Some(g) = guard {
            g.check(&tx, id)?;
        }
        let mut record = tx
            .query_row(
                &format!("{SELECT_INTAKE} WHERE id = ?1"),
                [id],
                IntakeRecord::from_row,
            )
            .map_err(db_error)?;
        let now = Utc::now().timestamp();
        let (attempt, terminal) = if let Some(index) = media_index {
            let media = record
                .media
                .get_mut(index)
                .ok_or_else(|| KError::BadRequest("Media index not found".into()))?;
            media.attempt_count += 1;
            let terminal = terminal_error || media.attempt_count >= MAX_ATTEMPTS;
            media.status = if terminal { "failed" } else { "retrying" }.into();
            media.error = Some(error.into());
            media.next_retry_at = (!terminal).then_some(now + 30 * media.attempt_count as i64);
            (media.attempt_count, terminal)
        } else {
            (
                record.attempt_count + 1,
                terminal_error
                    || record.attempt_count + 1 >= MAX_ATTEMPTS
                    || record.review_decision.is_some(),
            )
        };
        let next = if terminal {
            None
        } else if media_index.is_some() {
            record
                .media
                .iter()
                .filter(|media| matches!(media.status.as_str(), "queued" | "retrying"))
                .map(|media| media.next_retry_at.unwrap_or(now))
                .min()
        } else {
            Some(now + 30 * attempt as i64)
        };
        tx.execute(
            "UPDATE intakes SET media_json = ?1, attempt_count = ?2, status = ?3, next_retry_at = ?4, error = ?5, state_version = state_version + 1, updated_at = ?6 WHERE id = ?7",
            params![serde_json::to_string(&record.media)?, if media_index.is_none() { attempt } else { record.attempt_count }, if terminal { "failed" } else { "retrying" }, next, error, now, id]).map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(())
    }

    pub fn reset_interrupted(&self, cache_dir: &Path) -> Result<(), KError> {
        let conn = self.db.get().map_err(db_error)?;
        conn.execute(
            "UPDATE intakes SET status = CASE WHEN review_decision = 'approved' THEN 'approved' WHEN media_count IS NULL THEN 'queued' ELSE 'retrying' END, next_retry_at = ?1, state_version = state_version + 1, updated_at = ?1 WHERE status IN ('resolving', 'downloading', 'importing')",
            [Utc::now().timestamp()]).map_err(db_error)?;
        let ids: Vec<i64> = {
            let mut stmt = conn.prepare("SELECT id FROM intakes WHERE status IN ('staged', 'retrying', 'approved') AND media_count IS NOT NULL").map_err(db_error)?;
            stmt.query_map([], |row| row.get(0))
                .map_err(db_error)?
                .collect::<Result<_, _>>()
                .map_err(db_error)?
        };
        drop(conn);
        for id in ids {
            self.reconcile_staged_media(id, cache_dir)?;
        }
        Ok(())
    }

    fn reconcile_staged_media(&self, id: i64, cache_dir: &Path) -> Result<(), KError> {
        let mut record = self.get_any(id)?;
        let mut changed = false;
        for media in &mut record.media {
            if media.status != "staged" {
                continue;
            }
            let expected_path = format!("intake-staging/{id}/{}/original", media.media_index);
            let valid = media.staging_path.as_deref() == Some(expected_path.as_str())
                && media.file_size.is_some_and(|size| size > 0)
                && media
                    .content_hash
                    .as_ref()
                    .is_some_and(|hash| hash.len() == 64)
                && staging_file_matches(
                    &cache_dir.join(&expected_path),
                    media.file_size.unwrap_or(0),
                    media.content_hash.as_deref().unwrap_or_default(),
                );
            if !valid {
                let staged_path = cache_dir.join(&expected_path);
                if staged_path.is_file() {
                    let quarantine = cache_dir.join("intake-quarantine");
                    fs::create_dir_all(&quarantine)?;
                    fs::rename(
                        &staged_path,
                        quarantine.join(format!(
                            "intake-{id}-{}-{}.bin",
                            media.media_index,
                            Uuid::new_v4().simple()
                        )),
                    )?;
                }
                media.status = "retrying".into();
                media.staging_path = None;
                media.content_hash = None;
                media.file_size = None;
                media.mime_type = None;
                media.width = None;
                media.height = None;
                media.next_retry_at = None;
                media.error = Some("Staged file requires download after restart".into());
                changed = true;
            }
        }
        if changed {
            let mut conn = self.db.get().map_err(db_error)?;
            let tx = conn
                .transaction_with_behavior(TransactionBehavior::Immediate)
                .map_err(db_error)?;
            let now = Utc::now().timestamp();
            let updated = tx.execute("UPDATE intakes SET media_json = ?1, status = 'retrying', next_retry_at = ?2, state_version = state_version + 1, updated_at = ?2 WHERE id = ?3 AND state_version = ?4",
                params![serde_json::to_string(&record.media)?, now, id, record.state_version]).map_err(db_error)?;
            if updated != 1 {
                return Err(KError::Conflict(
                    "Intake changed during startup recovery".into(),
                ));
            }
            tx.commit().map_err(db_error)?;
        }
        Ok(())
    }

    fn retry_failed(
        &self,
        owner: i32,
        id: i64,
        restore_hidden: bool,
    ) -> Result<IntakeRecord, KError> {
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let mut record = tx
            .query_row(
                &format!("{SELECT_INTAKE} WHERE id = ?1 AND owner_user_id = ?2 AND (history_hidden_at IS NOT NULL) = ?3"),
                params![id, owner, restore_hidden],
                IntakeRecord::from_row,
            )
            .optional()
            .map_err(db_error)?
            .ok_or_else(|| KError::NotFound("Intake not found".into()))?;
        if record.status != "failed" {
            return Err(KError::Conflict(
                "Only failed intakes can be retried".into(),
            ));
        }
        for media in &mut record.media {
            if media.status == "failed" {
                media.status = "retrying".into();
                media.attempt_count = 0;
                media.next_retry_at = None;
                media.error = None;
            }
        }
        let status = if record.review_decision.as_deref() == Some("approved") {
            "importing"
        } else if record.media_count.is_none() {
            "queued"
        } else {
            "retrying"
        };
        let now = Utc::now().timestamp();
        tx.execute("UPDATE intakes SET history_hidden_at = NULL, media_json = ?1, status = ?2, attempt_count = 0, next_retry_at = ?3, error = NULL, state_version = state_version + 1, updated_at = ?3 WHERE id = ?4",
            params![serde_json::to_string(&record.media)?, status, now, id]).map_err(db_error)?;
        let record = tx
            .query_row(
                &format!("{SELECT_INTAKE} WHERE id=?1"),
                [id],
                IntakeRecord::from_row,
            )
            .map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        Ok(record)
    }

    pub fn review(
        &self,
        owner: i32,
        id: i64,
        selected: Option<&[usize]>,
        create_diff_group: bool,
        cache_dir: &Path,
    ) -> Result<IntakeRecord, KError> {
        self.review_with_tags(owner, id, selected, create_diff_group, &[], cache_dir)
    }

    pub fn review_with_tags(
        &self,
        owner: i32,
        id: i64,
        selected: Option<&[usize]>,
        create_diff_group: bool,
        selected_tag_ids: &[i64],
        cache_dir: &Path,
    ) -> Result<IntakeRecord, KError> {
        self.review_with_tags_mode(
            owner,
            id,
            selected,
            create_diff_group,
            selected_tag_ids,
            cache_dir,
            false,
        )
    }

    pub fn approve_and_import(
        &self,
        owner: i32,
        id: i64,
        selected: &[usize],
        create_diff_group: bool,
        selected_tag_ids: &[i64],
        cache_dir: &Path,
        items: &ItemService,
    ) -> Result<IntakeRecord, KError> {
        // Approval and claiming happen in one transaction. The periodic worker
        // cannot claim this record between saving the selection and importing.
        let intake = self.review_with_tags_mode(
            owner,
            id,
            Some(selected),
            create_diff_group,
            selected_tag_ids,
            cache_dir,
            true,
        )?;
        self.import_claimed(intake, cache_dir, items)
    }

    pub fn retry_and_import(
        &self,
        owner: i32,
        id: i64,
        restore_hidden: bool,
        cache_dir: &Path,
        items: &ItemService,
    ) -> Result<IntakeRecord, KError> {
        let intake = self.retry_failed(owner, id, restore_hidden)?;
        if intake.status == "importing" {
            self.import_claimed(intake, cache_dir, items)
        } else {
            Ok(intake)
        }
    }

    pub(crate) fn import_claimed(
        &self,
        intake: IntakeRecord,
        cache_dir: &Path,
        items: &ItemService,
    ) -> Result<IntakeRecord, KError> {
        let paths: Vec<_> = intake
            .media
            .iter()
            .filter(|media| media.selected == Some(true))
            .map(|media| {
                (
                    media.media_index,
                    cache_dir.join(format!(
                        "intake-staging/{}/{}/original",
                        intake.id, media.media_index
                    )),
                )
            })
            .collect();
        if let Err(error) = items.import_approved_intake(intake.id, &paths) {
            let message = match &error {
                KError::Conflict(message) | KError::BadRequest(message) => message.as_str(),
                _ => "Local intake import failed",
            };
            let conn = self.db.get().map_err(db_error)?;
            conn.execute(
                "UPDATE intakes SET status = 'failed', error = ?1, next_retry_at = NULL, state_version = state_version + 1, updated_at = ?2 WHERE id = ?3 AND state_version = ?4 AND status = 'importing'",
                params![message, Utc::now().timestamp(), intake.id, intake.state_version],
            ).map_err(db_error)?;
            return Err(error);
        }
        self.get(intake.owner_user_id, intake.id)
    }

    fn review_with_tags_mode(
        &self,
        owner: i32,
        id: i64,
        selected: Option<&[usize]>,
        create_diff_group: bool,
        selected_tag_ids: &[i64],
        cache_dir: &Path,
        import_immediately: bool,
    ) -> Result<IntakeRecord, KError> {
        let snapshot = self.get(owner, id)?;
        if snapshot.status != "staged"
            || snapshot.review_decision.is_some()
            || snapshot.media_count != Some(snapshot.media.len())
        {
            return Err(KError::Conflict("Intake is not ready for review".into()));
        }
        if !staging_complete(&snapshot, cache_dir) {
            return Err(KError::Conflict(
                "A staged media file is missing or changed".into(),
            ));
        }
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let mut record = tx
            .query_row(
                &format!("{SELECT_INTAKE} WHERE id = ?1 AND owner_user_id = ?2"),
                params![id, owner],
                IntakeRecord::from_row,
            )
            .optional()
            .map_err(db_error)?
            .ok_or_else(|| KError::NotFound("Intake not found".into()))?;
        if record.state_version != snapshot.state_version
            || record.status != "staged"
            || record.review_decision.is_some()
            || record.media_count != Some(record.media.len())
        {
            return Err(KError::Conflict("Intake is not ready for review".into()));
        }
        let mut indexes = BTreeSet::new();
        if let Some(selected) = selected {
            for index in selected {
                if *index >= record.media.len() || !indexes.insert(*index) {
                    return Err(KError::BadRequest("Invalid media selection".into()));
                }
            }
            if indexes.is_empty() || (create_diff_group && indexes.len() < 2) {
                return Err(KError::BadRequest(
                    "Select at least one media; a diff group requires two".into(),
                ));
            }
        }
        for media in &mut record.media {
            if media.status != "staged" {
                return Err(KError::Conflict("Media is not fully staged".into()));
            }
            media.selected = Some(indexes.contains(&media.media_index));
            if media.selected == Some(false) {
                media.status = "skipped".into();
            }
        }
        let decision = if selected.is_some() {
            "approved"
        } else {
            "rejected"
        };
        let status = if selected.is_some() {
            if import_immediately {
                "importing"
            } else {
                "approved"
            }
        } else {
            "rejected"
        };
        let options = if selected.is_some() {
            let mut tags = selected_tag_ids.to_vec();
            if tags.iter().any(|tag_id| *tag_id <= 0) {
                return Err(KError::BadRequest("Invalid tag selection".into()));
            }
            tags.sort_unstable();
            tags.dedup();
            for tag_id in &tags {
                let exists: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM tags WHERE id = ?1 AND is_delete = 0)",
                        [tag_id],
                        |row| row.get(0),
                    )
                    .map_err(db_error)?;
                if !exists {
                    return Err(KError::BadRequest("Tag not found or deleted".into()));
                }
            }
            json!({"selected_media_indexes": indexes, "group_mode": if create_diff_group { "diff" } else { "none" }, "selected_tag_ids": tags})
        } else {
            json!({})
        };
        let now = Utc::now().timestamp();
        tx.execute(
            "UPDATE intakes SET media_json = ?1, review_decision = ?2, import_options_json = ?3, reviewed_by = ?4, reviewed_at = ?5, status = ?6, next_retry_at = NULL, state_version = state_version + 1, updated_at = ?5 WHERE id = ?7 AND state_version = ?8",
            params![serde_json::to_string(&record.media)?, decision, options.to_string(), owner, now, status, id, record.state_version]).map_err(db_error)?;
        tx.commit().map_err(db_error)?;
        self.get(owner, id)
    }

    pub fn reopen_review(
        &self,
        owner: i32,
        id: i64,
        cache_dir: &Path,
    ) -> Result<IntakeRecord, KError> {
        let mut record = self.get(owner, id)?;
        let rejected =
            record.status == "rejected" && record.review_decision.as_deref() == Some("rejected");
        let failed =
            record.status == "failed" && record.review_decision.as_deref() == Some("approved");
        if record.history_hidden
            || !(rejected || failed)
            || record.media.iter().any(|media| media.item_id.is_some())
        {
            return Err(KError::Conflict("This intake cannot be reopened".into()));
        }
        for media in &mut record.media {
            media.selected = None;
            if media.status == "skipped" {
                media.status = "staged".into();
            }
        }
        // Hash outside the write transaction, then guard against concurrent review or hiding.
        let requeue = rejected && !staging_complete(&record, cache_dir);
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        let status = if requeue { "queued" } else { "staged" };
        if requeue {
            record.media.clear();
        }
        let changed = tx.execute("UPDATE intakes SET media_json = ?1, review_decision = NULL, import_options_json = '{}',
            reviewed_by = NULL, reviewed_at = NULL, status = ?2, error = NULL, next_retry_at = NULL,
            media_count = CASE WHEN ?3 THEN NULL ELSE media_count END,
            fetched_at = CASE WHEN ?3 THEN NULL ELSE fetched_at END,
            attempt_count = CASE WHEN ?3 THEN 0 ELSE attempt_count END,
            state_version = state_version + 1, updated_at = ?4
            WHERE id = ?5 AND owner_user_id = ?6 AND state_version = ?7 AND history_hidden_at IS NULL AND status = ?8",
            params![serde_json::to_string(&record.media)?, status, requeue, Utc::now().timestamp(), id, owner, record.state_version, record.status]).map_err(db_error)?;
        if changed != 1 {
            return Err(KError::Conflict("Intake changed during review".into()));
        }
        if requeue {
            // The downloader reuses files by index. Never reuse a partial or changed set.
            let staging = cache_dir.join("intake-staging").join(id.to_string());
            if staging.try_exists()? {
                let quarantine = cache_dir.join("intake-quarantine");
                fs::create_dir_all(&quarantine)?;
                fs::rename(
                    staging,
                    quarantine.join(format!("intake-{id}-{}", Uuid::new_v4().simple())),
                )?;
            }
        }
        tx.commit().map_err(db_error)?;
        drop(conn);
        self.get(owner, id)
    }

    /// Resolve once before mutation: pagination and changing statuses cannot shrink the operation.
    fn history_targets(
        &self,
        owner: i32,
        selection: &IntakeHistorySelection,
    ) -> Result<Vec<(i64, String)>, KError> {
        let empty = IntakeHistoryFilter::default();
        let (filter, ids, excluded) = match selection {
            IntakeHistorySelection::Ids { ids } => {
                if ids.is_empty() || ids.iter().any(|id| *id <= 0) {
                    return Err(KError::BadRequest("请选择有效的历史记录".into()));
                }
                (&empty, Some(serde_json::to_string(ids)?), BTreeSet::new())
            }
            IntakeHistorySelection::Filter {
                filter,
                excluded_ids,
            } => (filter, None, excluded_ids.iter().copied().collect()),
        };
        let q = filter.q.as_deref().unwrap_or("").trim();
        let artist = filter.artist_id.as_deref().unwrap_or("").trim();
        let artist_search = filter.artist.as_deref().unwrap_or("").trim();
        if q.chars().count() > 200 || artist.len() > 32 || artist_search.chars().count() > 200 {
            return Err(KError::BadRequest("Intake search is too long".into()));
        }
        let conn = self.db.get().map_err(db_error)?;
        let mut statement = conn.prepare(&format!("SELECT id, status FROM intakes WHERE {HISTORY_FILTER} AND (?6 IS NULL OR id IN (SELECT value FROM json_each(?6))) AND (?7 IS NULL OR provider=?7) ORDER BY id DESC")).map_err(db_error)?;
        let rows = statement
            .query_map(
                params![
                    owner,
                    filter.status,
                    q,
                    artist,
                    artist_search,
                    ids,
                    filter.provider
                ],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?)),
            )
            .map_err(db_error)?;
        rows.filter_map(|row| match row {
            Ok((id, _)) if excluded.contains(&id) => None,
            other => Some(other.map_err(db_error)),
        })
        .collect()
    }

    pub fn batch_retry(
        &self,
        owner: i32,
        selection: &IntakeHistorySelection,
        cache_dir: &Path,
        items: &ItemService,
    ) -> Result<IntakeBatchResult, KError> {
        let targets = self.history_targets(owner, selection)?;
        let mut result = IntakeBatchResult {
            matched_count: targets.len(),
            ..Default::default()
        };
        for (id, status) in targets {
            if status != "failed" {
                result.skipped_count += 1;
                continue;
            }
            match self.retry_and_import(owner, id, false, cache_dir, items) {
                Ok(_) => result.success_count += 1,
                Err(error) => result.failures.push(IntakeBatchFailure {
                    id,
                    error: error.to_string(),
                }),
            }
        }
        Ok(result)
    }

    pub fn batch_hide(
        &self,
        owner: i32,
        selection: &IntakeHistorySelection,
    ) -> Result<IntakeBatchResult, KError> {
        let targets = self.history_targets(owner, selection)?;
        let mut result = IntakeBatchResult {
            matched_count: targets.len(),
            ..Default::default()
        };
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(db_error)?;
        for (id, status) in targets {
            let changed = tx.execute("UPDATE intakes SET history_hidden_at = ?1, updated_at = ?1 WHERE id = ?2 AND owner_user_id = ?3 AND history_hidden_at IS NULL AND status = ?4 AND status IN ('imported', 'rejected', 'failed')", params![Utc::now().timestamp(), id, owner, status]).map_err(db_error)?;
            if changed == 1 {
                result.success_count += 1;
            } else {
                result.skipped_count += 1;
            }
        }
        tx.commit().map_err(db_error)?;
        Ok(result)
    }

    pub fn hide_history(&self, owner: i32, id: i64) -> Result<(), KError> {
        let result = self.batch_hide(owner, &IntakeHistorySelection::Ids { ids: vec![id] })?;
        if result.success_count != 1 {
            return Err(KError::Conflict(
                "仅已导入、已拒绝或失败的历史可以隐藏".into(),
            ));
        }
        Ok(())
    }

    pub fn hide_imported(&self, owner: i32, id: Option<i64>) -> Result<usize, KError> {
        let conn = self.db.get().map_err(db_error)?;
        let changed = conn.execute(
            "UPDATE intakes SET history_hidden_at = ?1, updated_at = ?1 WHERE owner_user_id = ?2 AND status = 'imported' AND history_hidden_at IS NULL AND (?3 IS NULL OR id = ?3)",
            params![Utc::now().timestamp(), owner, id]).map_err(db_error)?;
        if id.is_some() && changed == 0 {
            return Err(KError::Conflict(
                "Only imported intake history can be hidden".into(),
            ));
        }
        Ok(changed)
    }
}

fn staging_complete(record: &IntakeRecord, cache_dir: &Path) -> bool {
    !record.media.is_empty()
        && record.media_count == Some(record.media.len())
        && record.media.iter().all(|media| {
            let expected = format!(
                "intake-staging/{}/{}/original",
                record.id, media.media_index
            );
            media.status == "staged"
                && media.staging_path.as_deref() == Some(expected.as_str())
                && staging_file_matches(
                    &cache_dir.join(expected),
                    media.file_size.unwrap_or(0),
                    media.content_hash.as_deref().unwrap_or_default(),
                )
        })
}

fn staging_file_matches(path: &Path, expected_size: i64, expected_hash: &str) -> bool {
    let Ok(file) = File::open(path) else {
        return false;
    };
    if file.metadata().map(|metadata| metadata.len()).ok() != Some(expected_size as u64) {
        return false;
    }
    let mut file = file;
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let Ok(read) = file.read(&mut buffer) else {
            return false;
        };
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
    }
    format!("{:x}", digest.finalize()) == expected_hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;

    fn insert_intake(database: &TestDatabase, source_key: &str) -> i64 {
        let conn = database.pool.get().unwrap();
        let now = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, created_at, updated_at) VALUES (1, 'pixiv', ?1, ?2, 'resolving', ?3, ?3)",
            params![source_key, format!("https://www.pixiv.net/artworks/{source_key}"), now],
        ).unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn resolving_without_author_name_preserves_existing_feed_metadata() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "123");
        database
            .pool
            .get()
            .unwrap()
            .execute(
                "UPDATE intakes SET metadata_json=?1 WHERE id=?2",
                params![
                    json!({"author_name":"原作者", "credential_id":"cred"}).to_string(),
                    id
                ],
            )
            .unwrap();
        service
            .resolved(
                id,
                1,
                json!({"title":"作品", "author_key":"7"}),
                vec!["https://i.pximg.net/test.jpg".into()],
            )
            .unwrap();
        let record = service.get(1, id).unwrap();
        assert_eq!(record.author_name.as_deref(), Some("原作者"));
        assert_eq!(record.metadata["credential_id"], "cred");
    }

    #[test]
    fn manual_queue_validates_urls_credentials_and_deduplicates_hidden_records() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let conn = database.pool.get().unwrap();
        conn.execute("INSERT INTO external_credentials(id,owner_user_id,provider,display_name,encrypted_secret,created_at,updated_at,sync_state_json) VALUES('test',1,'pixiv','test','unused',1,1,?1)", [json!({"v":1,"account_key":"123"}).to_string()]).unwrap();
        drop(conn);
        let first = service
            .enqueue_manual(1, " Pixiv.net/en/artworks/00042?x=1 ", "test")
            .unwrap();
        assert_eq!(first.source_url, "https://www.pixiv.net/artworks/42");
        assert_eq!(first.metadata["credential_account_key"], "123");
        assert_eq!(first.origin_key.as_deref(), Some("manual"));
        assert!(
            service
                .enqueue_manual(2, "https://www.pixiv.net/artworks/43", "test")
                .is_err()
        );
        database
            .pool
            .get()
            .unwrap()
            .execute(
                "UPDATE intakes SET history_hidden_at=1 WHERE id=?1",
                [first.id],
            )
            .unwrap();
        assert!(matches!(
            service.enqueue_manual(1, "https://www.pixiv.net/artworks/42", "test"),
            Err(KError::Conflict(_))
        ));
        for url in [
            "http://www.pixiv.net/artworks/44",
            "https://www.pixiv.net.evil.test/artworks/44",
            "https://www.pixiv.net/users/44",
            "https://www.pixiv.net/artworks/0",
            "https://user@www.pixiv.net/artworks/44",
            "www.pixiv.net.evil.test/artworks/44",
            "//www.pixiv.net@evil.test/artworks/44",
            "artworks/44",
        ] {
            assert!(service.enqueue_manual(1, url, "test").is_err(), "{url}");
        }

        let urls = [
            "https://www.pixiv.net/artworks/42",
            "//pixiv.net/en/artworks/0042?x=1",
            "https://example.test/artworks/43",
            "www.pixiv.net/artworks/43",
            "https://www.pixiv.net/artworks/00043#example",
            "x.com/example/status/43",
            "https://twitter.com/i/web/status/43/photo/2?s=20",
        ]
        .map(String::from);
        assert!(matches!(
            service.enqueue_manual_batch(2, &urls, "test"),
            Err(KError::BadRequest(_))
        ));
        let outcomes = service.enqueue_manual_batch(1, &urls, "test").unwrap();
        let [
            ManualIntakeOutcome::Existing {
                id: existing_id, ..
            },
            ManualIntakeOutcome::Duplicate,
            ManualIntakeOutcome::Invalid,
            ManualIntakeOutcome::Added { id },
            ManualIntakeOutcome::Duplicate,
            ManualIntakeOutcome::Added { id: x_id },
            ManualIntakeOutcome::Duplicate,
        ] = outcomes.as_slice()
        else {
            panic!("Unexpected outcomes: {outcomes:?}");
        };
        assert_eq!(*existing_id, first.id);
        let added = service.get(1, *id).unwrap();
        assert_eq!(added.status, "queued");
        assert_eq!(added.source_url, "https://www.pixiv.net/artworks/43");
        assert_eq!(added.metadata["credential_account_key"], "123");
        let x = service.get(1, *x_id).unwrap();
        assert_eq!(x.source_key, added.source_key);
        assert_eq!(x.provider, "x");
        assert_eq!(x.metadata, json!({}));
        assert_eq!(x.blocked_reason, None);

        assert_eq!(
            service.enqueue_manual_batch(1, &urls, "test").unwrap()[3],
            ManualIntakeOutcome::Existing {
                id: *id,
                intake_status: "queued".into()
            }
        );
        assert!(matches!(
            service.enqueue_manual_batch(1, &vec![urls[0].clone(); MAX_MANUAL_LINKS + 1], "test"),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn bilibili_dynamic_and_image_aliases_deduplicate_without_credentials() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let links = [
            "t.bilibili.com/42",
            "https://www.bilibili.com/opus/42?share=1",
            "http://i2.hdslb.com/bfs/new_dyn/image.png@640w.webp",
            "https://i0.hdslb.com/bfs/new_dyn/image.png",
            "http://album.biliimg.com/bfs/new_dyn/image.png@640w.webp",
            "https://album.biliimg.com/bfs/new_dyn/image.png",
            "https://i0.hdslb.com.example.test/bfs/new_dyn/image.png",
        ]
        .map(String::from);
        let results = service.enqueue_manual_batch(1, &links, "").unwrap();
        let [
            ManualIntakeOutcome::Added { id: dynamic_id },
            ManualIntakeOutcome::Duplicate,
            ManualIntakeOutcome::Added { id: image_id },
            ManualIntakeOutcome::Duplicate,
            ManualIntakeOutcome::Added { id: album_id },
            ManualIntakeOutcome::Duplicate,
            ManualIntakeOutcome::Invalid,
        ] = results.as_slice()
        else {
            panic!("Unexpected outcomes: {results:?}");
        };
        let dynamic = service.get(1, *dynamic_id).unwrap();
        let image = service.get(1, *image_id).unwrap();
        let album = service.get(1, *album_id).unwrap();
        assert_eq!(dynamic.source_url, "https://t.bilibili.com/42");
        assert_eq!(
            image.source_url,
            "https://i0.hdslb.com/bfs/new_dyn/image.png"
        );
        assert_eq!(
            album.source_url,
            "https://album.biliimg.com/bfs/new_dyn/image.png"
        );
        for entry in [&dynamic, &image, &album] {
            assert_eq!(entry.provider, "bilibili");
            assert!(entry.blocked_reason.is_none());
            assert_eq!(entry.metadata, json!({}));
        }
        let due = service.due_records(0, &[]).unwrap();
        assert_eq!(
            due.iter().map(|entry| entry.id).collect::<Vec<_>>(),
            [*dynamic_id, *image_id, *album_id]
        );
    }

    #[test]
    fn manual_batch_rolls_back_inserts_on_database_failure() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let conn = database.pool.get().unwrap();
        conn.execute_batch(
            "INSERT INTO external_credentials(id,owner_user_id,provider,display_name,encrypted_secret,created_at,updated_at)
             VALUES('test',1,'pixiv','test','unused',1,1);
             CREATE TRIGGER fail_second_manual_insert BEFORE INSERT ON intakes WHEN NEW.source_key = '44'
             BEGIN SELECT RAISE(ABORT, 'test batch rollback'); END;",
        ).unwrap();
        drop(conn);
        let urls = [
            "https://pixiv.net/artworks/43",
            "https://pixiv.net/artworks/44",
        ]
        .map(String::from);
        assert!(service.enqueue_manual_batch(1, &urls, "test").is_err());
        assert!(matches!(
            service
                .enqueue_manual_batch(1, &urls[..1], "test")
                .unwrap()
                .as_slice(),
            [ManualIntakeOutcome::Added { .. }]
        ));
    }

    #[test]
    fn due_queue_keeps_legacy_and_approved_records_when_account_is_unavailable() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let conn = database.pool.get().unwrap();
        conn.execute("INSERT INTO external_credentials(id,owner_user_id,provider,display_name,encrypted_secret,created_at,updated_at,sync_state_json) VALUES('test',1,'pixiv','test','unused',1,1,?1)",
            [json!({"v":1,"account_key":"current"}).to_string()]).unwrap();
        for (key, status, metadata) in [
            ("legacy", "queued", json!({"credential_id":"test"})),
            (
                "old",
                "queued",
                json!({"credential_id":"test","credential_account_key":"old"}),
            ),
            (
                "approved",
                "approved",
                json!({"credential_id":"removed","credential_account_key":"old"}),
            ),
        ] {
            conn.execute("INSERT INTO intakes(owner_user_id,provider,source_key,source_url,status,metadata_json,created_at,updated_at) VALUES(1,'pixiv',?1,?2,?3,?4,1,1)", params![key,format!("https://example.test/{key}"),status,metadata.to_string()]).unwrap();
        }
        drop(conn);
        let keys = service
            .due_records(0, &[])
            .unwrap()
            .into_iter()
            .map(|row| row.source_key)
            .collect::<Vec<_>>();
        assert!(keys.contains(&"legacy".to_string()));
        assert!(keys.contains(&"approved".to_string()));
        assert!(!keys.contains(&"old".to_string()));
        let backed_off = service.due_records(0, &["pixiv"]).unwrap();
        assert_eq!(backed_off.len(), 1);
        assert_eq!(backed_off[0].source_key, "approved");
    }

    #[test]
    fn staged_page_uses_fetch_order_before_pagination_and_keeps_history_order() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let ids: Vec<_> = (0..3)
            .map(|index| insert_intake(&database, &format!("sort-{index}")))
            .collect();
        let conn = database.pool.get().unwrap();
        for (id, fetched) in [(ids[0], 30), (ids[1], 10), (ids[2], 10)] {
            conn.execute("UPDATE intakes SET status = 'staged', fetched_at = ?1, updated_at = 999 WHERE id = ?2", params![fetched, id]).unwrap();
        }
        let first = service
            .list_page(1, 1, 1, Some("staged"), None, None)
            .unwrap();
        assert_eq!(first.items[0].id, ids[1]);
        assert_eq!(first.items[0].fetched_at, Some(10));
        assert_eq!(
            service
                .list_page(1, 2, 1, Some("staged"), None, None)
                .unwrap()
                .items[0]
                .id,
            ids[2]
        );
        assert_eq!(
            service
                .list_page(1, 3, 1, Some("staged"), None, None)
                .unwrap()
                .items[0]
                .id,
            ids[0]
        );
        assert_eq!(
            service.list_page(1, 1, 1, None, None, None).unwrap().items[0].id,
            ids[2]
        );
    }

    #[test]
    fn fetch_time_is_recorded_only_after_last_media_download() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "fetched-time");
        let media = vec![
            IntakeMedia::queued(0, "first".into()),
            IntakeMedia::queued(1, "second".into()),
        ];
        let conn = database.pool.get().unwrap();
        conn.execute("UPDATE intakes SET status = 'downloading', media_json = ?1, media_count = 2 WHERE id = ?2", params![serde_json::to_string(&media).unwrap(), id]).unwrap();
        service
            .media_staged(id, 0, "first", "hash", 1, "image/png")
            .unwrap();
        assert_eq!(service.get(1, id).unwrap().fetched_at, None);
        conn.execute(
            "UPDATE intakes SET status = 'downloading' WHERE id = ?1",
            [id],
        )
        .unwrap();
        service
            .media_staged(id, 1, "second", "hash", 1, "image/png")
            .unwrap();
        let downloaded = service.get(1, id).unwrap();
        assert_eq!(downloaded.status, "staged");
        assert!(downloaded.fetched_at.is_some());
        conn.execute(
            "UPDATE intakes SET updated_at = updated_at + 100 WHERE id = ?1",
            [id],
        )
        .unwrap();
        assert_eq!(
            service.get(1, id).unwrap().fetched_at,
            downloaded.fetched_at
        );
    }

    #[test]
    fn filtered_batches_cover_all_pages_and_preserve_ownership_exclusions_and_active_rows() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let config = database.config();
        let items = ItemService::new(database.pool.clone(), config.clone());
        let conn = database.pool.get().unwrap();
        conn.execute("INSERT INTO users (id, username, password_hash, role) VALUES (2, 'other', 'test-only', 5)", []).unwrap();
        let mut ids = Vec::new();
        for index in 0..30 {
            let status = if index < 25 {
                "failed"
            } else {
                ["imported", "rejected", "staged", "failed", "failed"][index - 25]
            };
            conn.execute("INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, metadata_json, origin_key, created_at, updated_at, history_hidden_at) VALUES (?1, 'pixiv', ?2, ?2, ?3, ?4, 'wrong-author', 1, 1, ?5)", params![if index == 29 { 2 } else { 1 }, format!("batch-{index}"), status, r#"{"title":"batch 100%_","author_key":"42"}"#, if index == 28 { Some(1) } else { None }]).unwrap();
            ids.push(conn.last_insert_rowid());
        }
        drop(conn);
        let filter = || IntakeHistoryFilter {
            q: Some("100%_".into()),
            artist_id: Some("42".into()),
            status: None,
            ..Default::default()
        };
        let selection = IntakeHistorySelection::Filter {
            filter: IntakeHistoryFilter {
                status: Some("failed".into()),
                ..filter()
            },
            excluded_ids: vec![ids[0]],
        };
        let retried = service
            .batch_retry(1, &selection, &config.cache_dir(), &items)
            .unwrap();
        assert_eq!(
            (
                retried.matched_count,
                retried.success_count,
                retried.skipped_count
            ),
            (24, 24, 0)
        );
        assert!(retried.failures.is_empty());
        assert_eq!(service.get(1, ids[0]).unwrap().status, "failed");
        for id in &ids[1..25] {
            assert_eq!(service.get(1, *id).unwrap().status, "queued");
        }
        assert_eq!(service.get(2, ids[29]).unwrap().status, "failed");
        assert_eq!(service.history_targets(1, &selection).unwrap().len(), 0);
        // The excluded failed row remains; all eligible terminal rows hide, active and staged rows do not.
        let hidden = service
            .batch_hide(
                1,
                &IntakeHistorySelection::Filter {
                    filter: filter(),
                    excluded_ids: vec![],
                },
            )
            .unwrap();
        assert_eq!(
            (
                hidden.matched_count,
                hidden.success_count,
                hidden.skipped_count
            ),
            (28, 3, 25)
        );
        assert_eq!(
            service
                .list_page(1, 1, 100, None, Some("100%_"), Some("42"))
                .unwrap()
                .total,
            25
        );
        assert_eq!(service.get(1, ids[0]).unwrap().status, "failed");
        assert!(
            service
                .retry_and_import(1, ids[0], false, &config.cache_dir(), &items)
                .is_err()
        );
        assert!(service.get(1, ids[0]).unwrap().history_hidden);
        assert!(service.retry_failed(2, ids[0], true).is_err());
        assert!(service.retry_failed(1, ids[25], true).is_err());
        let restored = service
            .retry_and_import(1, ids[0], true, &config.cache_dir(), &items)
            .unwrap();
        assert_eq!(restored.id, ids[0]);
        assert_eq!(restored.status, "queued");
        assert!(!restored.history_hidden);
        assert!(service.retry_failed(1, ids[0], true).is_err());
        let conn = database.pool.get().unwrap();
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM intakes", [], |row| row
                .get::<_, i64>(0))
                .unwrap(),
            30
        );
        assert!(
            service
                .batch_hide(1, &IntakeHistorySelection::Ids { ids: vec![] })
                .is_err()
        );
    }

    #[test]
    fn explicit_batches_deduplicate_targets_and_report_local_import_failures_without_stopping() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let config = database.config();
        let items = ItemService::new(database.pool.clone(), config.clone());
        let failed = insert_intake(&database, "batch-failed");
        let approved = insert_intake(&database, "batch-approved");
        let active = insert_intake(&database, "batch-active");
        database.pool.get().unwrap().execute("UPDATE intakes SET status = 'failed', review_decision = CASE WHEN id = ?1 THEN 'approved' ELSE NULL END WHERE id IN (?1, ?2)", params![approved, failed]).unwrap();
        let result = service
            .batch_retry(
                1,
                &IntakeHistorySelection::Ids {
                    ids: vec![failed, failed, approved, active, i64::MAX],
                },
                &config.cache_dir(),
                &items,
            )
            .unwrap();
        assert_eq!(
            (
                result.matched_count,
                result.success_count,
                result.skipped_count
            ),
            (3, 1, 1)
        );
        assert_eq!(result.failures.len(), 1);
        assert_eq!(result.failures[0].id, approved);
        assert_eq!(service.get(1, failed).unwrap().status, "queued");
        assert_eq!(service.get(1, approved).unwrap().status, "failed");
    }

    #[test]
    fn artist_search_matches_pending_and_batch_filters_across_pages() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let first = insert_intake(&database, "artist-one");
        let second = insert_intake(&database, "artist-two");
        let other = insert_intake(&database, "artist-other");
        let conn = database.pool.get().unwrap();
        for id in [first, second] {
            conn.execute(
                "UPDATE intakes SET status='staged', metadata_json=?1 WHERE id=?2",
                params![
                    json!({"author_name":"画师 Alice", "author_key":"12345"}).to_string(),
                    id
                ],
            )
            .unwrap();
        }
        conn.execute(
            "UPDATE intakes SET status='staged', metadata_json=?1 WHERE id=?2",
            params![
                json!({"author_name":"另一位", "author_key":"999"}).to_string(),
                other
            ],
        )
        .unwrap();
        drop(conn);
        for term in ["画师", "alice", "234"] {
            let page = service
                .list_page_filtered(
                    1,
                    2,
                    1,
                    Some("staged"),
                    None,
                    None,
                    Some("pixiv"),
                    Some(term),
                )
                .unwrap();
            assert_eq!(page.total, 2);
            assert_eq!(page.items.len(), 1);
            let targets = service
                .history_targets(
                    1,
                    &IntakeHistorySelection::Filter {
                        filter: IntakeHistoryFilter {
                            status: Some("staged".into()),
                            provider: Some("pixiv".into()),
                            artist: Some(term.into()),
                            ..Default::default()
                        },
                        excluded_ids: vec![],
                    },
                )
                .unwrap();
            assert_eq!(targets.len(), 2);
            assert!(targets.iter().all(|(id, _)| *id == first || *id == second));
        }
        assert_eq!(
            service
                .list_page_filtered(
                    1,
                    1,
                    20,
                    Some("staged"),
                    None,
                    None,
                    Some("other"),
                    Some("画师")
                )
                .unwrap()
                .total,
            0
        );
    }

    #[test]
    fn search_filters_all_pages_and_keeps_owner_and_hidden_boundaries() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let first = insert_intake(&database, "1001");
        let second = insert_intake(&database, "1002");
        let hidden = insert_intake(&database, "1003");
        let conn = database.pool.get().unwrap();
        for id in [first, second, hidden] {
            conn.execute("UPDATE intakes SET metadata_json = ?1, origin_key = '7', status = 'failed' WHERE id = ?2",
                params![json!({"title":"Example 100%_标题", "author_key":"9"}).to_string(), id]).unwrap();
        }
        conn.execute(
            "UPDATE intakes SET history_hidden_at = 1 WHERE id = ?1",
            [hidden],
        )
        .unwrap();
        drop(conn);
        let result = service
            .list_page(1, 2, 1, Some("failed"), Some("100%_"), Some("9"))
            .unwrap();
        assert_eq!(result.total, 2);
        assert_eq!(result.items[0].id, first);
        assert_eq!(
            service
                .list_page(1, 1, 20, None, Some("EXAMPLE"), None)
                .unwrap()
                .total,
            2
        );
        assert_eq!(
            service
                .list_page(1, 1, 20, None, Some("标题"), None)
                .unwrap()
                .total,
            2
        );
        assert_eq!(
            service
                .list_page(1, 1, 20, None, Some("1002"), None)
                .unwrap()
                .items[0]
                .id,
            second
        );
        assert_eq!(
            service
                .list_page(1, 1, 20, None, Some("artworks/1001"), None)
                .unwrap()
                .total,
            1
        );
        assert_eq!(
            service
                .list_page(1, 1, 20, None, Some("not found"), None)
                .unwrap()
                .total,
            0
        );
        assert_eq!(
            service
                .list_page(1, 1, 20, Some("imported"), None, None)
                .unwrap()
                .total,
            0
        );
        assert_eq!(
            service
                .list_page(1, 1, 20, None, None, Some("7"))
                .unwrap()
                .total,
            0
        );
        assert_eq!(
            service.list_page(2, 1, 20, None, None, None).unwrap().total,
            0
        );
        assert!(matches!(
            service.list_page(1, 1, 20, None, Some(&"x".repeat(201)), None),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn one_link_has_one_record_and_partial_review_is_atomic() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "100");
        let conn = database.pool.get().unwrap();
        let duplicate = conn.execute(
            "INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, created_at, updated_at) VALUES (1, 'pixiv', '100', 'https://www.pixiv.net/artworks/100', 'queued', 1, 1)", [],
        );
        assert!(duplicate.is_err());
        drop(conn);

        service
            .resolved(
                id,
                100,
                json!({"title":"test"}),
                vec![
                    "https://i.pximg.net/a.png".into(),
                    "https://i.pximg.net/b.png".into(),
                    "https://i.pximg.net/c.png".into(),
                ],
            )
            .unwrap();
        for index in 0..3 {
            let claimed = service.claim_next().unwrap().unwrap();
            assert_eq!(claimed.id, id);
            let bytes = format!("test-media-{index}").into_bytes();
            let relative = format!("intake-staging/{id}/{index}/original");
            let path = database.config().cache_dir().join(&relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, &bytes).unwrap();
            service
                .media_staged(
                    id,
                    index,
                    &relative,
                    &format!("{:x}", Sha256::digest(&bytes)),
                    bytes.len() as i64,
                    "image/png",
                )
                .unwrap();
        }
        assert_eq!(service.get(1, id).unwrap().status, "staged");
        assert!(matches!(
            service.review(1, id, Some(&[0]), true, &database.config().cache_dir()),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.review(1, id, Some(&[0, 0]), false, &database.config().cache_dir()),
            Err(KError::BadRequest(_))
        ));
        let tag_id = database.insert_tag("review-tag");
        let approved = service
            .review_with_tags(
                1,
                id,
                Some(&[0, 2]),
                true,
                &[tag_id],
                &database.config().cache_dir(),
            )
            .unwrap();
        assert_eq!(approved.status, "approved");
        assert_eq!(approved.import_options["group_mode"], "diff");
        assert_eq!(approved.import_options["selected_tag_ids"], json!([tag_id]));
        assert_eq!(
            approved
                .media
                .iter()
                .map(|media| media.selected)
                .collect::<Vec<_>>(),
            vec![Some(true), Some(false), Some(true)]
        );
        assert_eq!(approved.media[1].status, "skipped");
        assert!(matches!(
            service.review(1, id, None, false, &database.config().cache_dir()),
            Err(KError::Conflict(_))
        ));
    }

    #[test]
    fn artwork_before_start_is_retained_for_deduplication_but_not_listed() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "old-artwork");
        let conn = database.pool.get().unwrap();
        conn.execute(
            "UPDATE intakes SET source_not_before_at = 200 WHERE id = ?1",
            [id],
        )
        .unwrap();
        drop(conn);
        service
            .resolved(
                id,
                100,
                json!({"title":"old"}),
                vec!["https://i.pximg.net/old.png".into()],
            )
            .unwrap();
        let retained = service.get(1, id).unwrap();
        assert_eq!(retained.status, "before_start");
        assert!(retained.media.is_empty());
        assert_eq!(
            service.list_page(1, 1, 20, None, None, None).unwrap().total,
            0
        );
        assert_eq!(
            database
                .pool
                .get()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM intakes", [], |row| row
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }

    #[test]
    fn interrupted_download_is_claimed_again_without_an_id_cursor() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "101");
        service
            .reset_interrupted(&database.config().cache_dir())
            .unwrap();
        let claimed = service.claim_next().unwrap().unwrap();
        assert_eq!(claimed.id, id);
        assert_eq!(claimed.status, "resolving");
        service.mark_failed(id, None, "temporary").unwrap();
        let record = service.get(1, id).unwrap();
        assert_eq!(record.status, "retrying");
        assert!(record.next_retry_at.is_some());
        assert_eq!(service.next_scheduled_at().unwrap(), record.next_retry_at);
    }

    #[test]
    fn one_page_failure_does_not_delay_other_queued_pages() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "103");
        service
            .resolved(
                id,
                100,
                json!({}),
                vec![
                    "https://i.pximg.net/a.png".into(),
                    "https://i.pximg.net/b.png".into(),
                ],
            )
            .unwrap();
        service.claim_next().unwrap().unwrap();
        service.mark_failed(id, Some(0), "temporary").unwrap();
        let record = service.get(1, id).unwrap();
        assert!(record.next_retry_at.unwrap() <= Utc::now().timestamp());
        assert!(record.media[0].next_retry_at.unwrap() > Utc::now().timestamp());
        assert_eq!(service.claim_next().unwrap().unwrap().id, id);
    }

    #[test]
    fn hourly_batch_can_claim_distinct_intakes_without_repeating_one_record() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let first = insert_intake(&database, "hourly-1");
        let second = insert_intake(&database, "hourly-2");
        for id in [first, second] {
            service
                .resolved(id, 100, json!({}), vec!["https://i.pximg.net/a.png".into()])
                .unwrap();
        }
        assert_eq!(
            service.claim_next_excluding(&[]).unwrap().unwrap().id,
            first
        );
        service.defer_until(first, Utc::now().timestamp()).unwrap();
        assert_eq!(service.claim_id_if_due(first).unwrap().unwrap().id, first);
        service
            .defer_until(first, Utc::now().timestamp() + 3600)
            .unwrap();
        assert!(service.claim_id_if_due(first).unwrap().is_none());
        assert_eq!(
            service.claim_next_excluding(&[first]).unwrap().unwrap().id,
            second
        );
        assert!(
            service
                .claim_next_excluding(&[first, second])
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn approved_intake_is_claimed_before_older_discovery_backlog() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let queued = insert_intake(&database, "priority-queued");
        let approved = insert_intake(&database, "priority-approved");
        let conn = database.pool.get().unwrap();
        conn.execute(
            "UPDATE intakes SET status = 'approved', review_decision = 'approved' WHERE id = ?1",
            [approved],
        )
        .unwrap();
        drop(conn);
        assert!(queued < approved);
        assert_eq!(
            service.claim_next_excluding(&[]).unwrap().unwrap().id,
            approved
        );
    }

    #[test]
    fn restart_rechecks_staged_file_and_redownloads_missing_approved_media() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "102");
        service
            .resolved(id, 100, json!({}), vec!["https://i.pximg.net/a.png".into()])
            .unwrap();
        service.claim_next().unwrap().unwrap();
        let bytes = b"staged image bytes";
        let hash = format!("{:x}", Sha256::digest(bytes));
        let relative = format!("intake-staging/{id}/0/original");
        let cache = database.config().cache_dir();
        let path = cache.join(&relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, bytes).unwrap();
        service
            .media_staged(id, 0, &relative, &hash, bytes.len() as i64, "image/png")
            .unwrap();
        service.review(1, id, Some(&[0]), false, &cache).unwrap();
        service.reset_interrupted(&cache).unwrap();
        assert_eq!(service.get(1, id).unwrap().status, "approved");

        std::fs::remove_file(path).unwrap();
        service.reset_interrupted(&cache).unwrap();
        let record = service.get(1, id).unwrap();
        assert_eq!(record.status, "retrying");
        assert_eq!(record.media[0].status, "retrying");
        assert!(record.media[0].content_hash.is_none());
        let claimed = service.claim_next().unwrap().unwrap();
        assert_eq!(claimed.status, "downloading");
    }

    #[test]
    fn restart_quarantines_changed_staged_file_before_retrying_download() {
        let database = TestDatabase::new();
        let service = IntakeService::new(database.pool.clone());
        let id = insert_intake(&database, "104");
        service
            .resolved(id, 100, json!({}), vec!["https://i.pximg.net/a.png".into()])
            .unwrap();
        service.claim_next().unwrap().unwrap();
        let original = b"original bytes";
        let relative = format!("intake-staging/{id}/0/original");
        let cache = database.config().cache_dir();
        let path = cache.join(&relative);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, original).unwrap();
        service
            .media_staged(
                id,
                0,
                &relative,
                &format!("{:x}", Sha256::digest(original)),
                original.len() as i64,
                "image/png",
            )
            .unwrap();
        fs::write(&path, b"corrupted data").unwrap();

        service.reset_interrupted(&cache).unwrap();
        let record = service.get(1, id).unwrap();
        assert_eq!(record.status, "retrying");
        assert_eq!(record.media[0].status, "retrying");
        assert!(!path.exists());
        let quarantined: Vec<_> = fs::read_dir(cache.join("intake-quarantine"))
            .unwrap()
            .collect::<Result<_, _>>()
            .unwrap();
        assert_eq!(quarantined.len(), 1);
        assert_eq!(fs::read(quarantined[0].path()).unwrap(), b"corrupted data");
    }
}

/// Every remote result commits against both the worker and credential snapshot.
pub struct IntakeGuard {
    pub job: String,
    pub lease: String,
    pub credential: Option<(String, i64)>,
    pub state_version: i64,
}
impl IntakeGuard {
    fn check(&self, tx: &rusqlite::Connection, id: i64) -> Result<(), KError> {
        let (credential_id, credential_version) = match &self.credential {
            Some((id, version)) => (Some(id), Some(version)),
            None => (None, None),
        };
        let valid: bool = tx
            .query_row(
                "SELECT EXISTS(
                SELECT 1 FROM intakes i JOIN jobs j ON j.id=?1
                WHERE i.id=?5 AND i.state_version=?6 AND j.status='running' AND j.worker_id=?2
                  AND ((?3 IS NULL AND i.provider IN ('x','bilibili') AND i.origin_key='manual') OR EXISTS(
                    SELECT 1 FROM external_credentials c WHERE c.id=?3 AND c.version=?4
                      AND c.id=json_extract(i.metadata_json,'$.credential_id')
                      AND c.owner_user_id=i.owner_user_id AND c.provider=i.provider
                      AND COALESCE(json_extract(c.sync_state_json,'$.blocked'), '')=''
                  ))
            )",
                params![
                    self.job,
                    self.lease,
                    credential_id,
                    credential_version,
                    id,
                    self.state_version
                ],
                |row| row.get(0),
            )
            .map_err(db_error)?;
        if !valid {
            return Err(KError::Conflict("Crawler snapshot changed".into()));
        }
        Ok(())
    }
}
