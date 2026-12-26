use crate::common::env::AppConfig;
use crate::common::file_type::{FileKind, FileType};
use crate::common::response::KError;
use crate::db::DbPool;
use crate::events::{
    EventKind, EventPayload, EventPublisher, ImportOutcome, ImportedItem, changes::TagChanges,
};
use crate::service::common::{common_insert, common_select, common_select_all, parse_datetime};
use crate::service::intake_service::IntakeMedia;
use chrono::Local;
use chrono::{DateTime, LocalResult, TimeZone, Utc};
use fast_image_resize as fir;
use image::ColorType;
use image::ImageEncoder;
use image::ImageReader;
use image::codecs::png::PngEncoder;
use jpeg_decoder::{Decoder as JpegDecoder, PixelFormat as JpegPixelFormat};
use psd::Psd;
use rusqlite::{OptionalExtension, Row, ToSql, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::io::{Cursor, Write};
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::{fs, io};
use uuid::Uuid;

// region: Item struct

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceUrl {
    pub url: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct Item {
    pub id: i64,
    pub name: String,

    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub updated_at: DateTime<Utc>,

    pub source_url: Vec<SourceUrl>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub duration: Option<i64>,

    pub file_type: FileType,
    pub file_path: String,
    pub file_size: Option<i64>,

    pub creator: i32,
    pub hash: Option<String>,
    pub diff_cover_id: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
pub struct DiffGroupMember {
    pub id: i64,
    pub name: String,

    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub created_at: DateTime<Utc>,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub updated_at: DateTime<Utc>,

    pub source_url: Vec<SourceUrl>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub duration: Option<i64>,

    pub file_type: FileType,
    pub file_path: String,
    pub file_size: Option<i64>,

    pub creator: i32,
    pub hash: Option<String>,
    pub diff_cover_id: Option<i64>,
}

#[derive(Debug, Clone)]
pub struct DeletedItem {
    pub item: Item,
    pub deleted_at: i64,
    pub deleted_by: Option<i32>,
}

#[derive(Debug, Clone, Deserialize, Serialize, Default)]
pub struct ReimportUnsupportedStats {
    pub scanned: usize,
    pub reimported: usize,
    pub errors: Vec<String>,
}

impl ReimportUnsupportedStats {
    pub fn merge_batches(previous: Option<Self>, current: Self) -> Self {
        let Some(mut previous) = previous else {
            return current;
        };

        previous.scanned += current.scanned;
        previous.reimported += current.reimported;
        previous.errors.extend(current.errors);
        previous
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct SnapshotRefreshScope {
    pub start_item_id: Option<i64>,
    pub end_item_id: Option<i64>,
    pub created_at_start: Option<i64>,
    pub created_at_end: Option<i64>,
    /// Captured when the Job is created, so a manual refresh has a stable
    /// target set even while new Items are being ingested.
    pub upper_item_id: i64,
}

impl Item {
    pub fn from(row: &Row) -> Result<Item, rusqlite::Error> {
        let source_urls_json: String = row.get(4)?;
        let source_urls: Vec<SourceUrl> =
            serde_json::from_str(&source_urls_json).unwrap_or_default();

        Ok(Item {
            id: row.get(0)?,
            name: row.get(1)?,
            created_at: parse_datetime(row, 2)?,
            updated_at: parse_datetime(row, 3)?,
            source_url: source_urls,
            width: row.get(5)?,
            height: row.get(6)?,
            duration: row.get(7)?,
            file_type: FileType::from_code(row.get(8)?),
            file_path: row.get(9)?,
            file_size: row.get(10)?,
            creator: row.get(11)?,
            hash: row.get(12)?,
            diff_cover_id: row.get(13)?,
        })
    }
}

impl From<Item> for DiffGroupMember {
    fn from(item: Item) -> Self {
        Self {
            id: item.id,
            name: item.name,
            created_at: item.created_at,
            updated_at: item.updated_at,
            source_url: item.source_url,
            width: item.width,
            height: item.height,
            duration: item.duration,
            file_type: item.file_type,
            file_path: item.file_path,
            file_size: item.file_size,
            creator: item.creator,
            hash: item.hash,
            diff_cover_id: item.diff_cover_id,
        }
    }
}

// endregion: Item struct

// region: ItemService struct

#[derive(Clone)]
pub struct ItemService {
    db: DbPool,
    config: Arc<AppConfig>,
    events: EventPublisher,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum ItemDerivativeKind {
    Cover,
    Snapshot,
}

struct ItemDerivativeTaskKey {
    relative_path: PathBuf,
    kind: ItemDerivativeKind,
}
struct ItemDerivativeTask {
    key: ItemDerivativeTaskKey,
    file_type: FileType,
    origin_width: i32,
    origin_height: i32,
}

struct PreparedIntakeMedia {
    index: usize,
    hash: String,
    file_type: FileType,
    relative_path: PathBuf,
    file_size: i64,
    width: u32,
    height: u32,
    duration: i64,
}

// endregion: ItemService struct

// region: ItemService implementation

impl ItemService {
    pub fn daily_added_counts(&self, boundaries: &[i64]) -> Result<Vec<i64>, KError> {
        if boundaries.len() < 2
            || boundaries.len() > 367
            || boundaries.windows(2).any(|w| {
                w[1].checked_sub(w[0])
                    .is_none_or(|delta| !(20 * 3600..=28 * 3600).contains(&delta))
            })
        {
            return Err(KError::BadRequest("Invalid daily boundaries".into()));
        }
        let conn = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let mut stmt = conn.prepare("SELECT COUNT(*) FROM items WHERE added_at >= ?1 AND added_at < ?2 AND deleted_at IS NULL AND file_type BETWEEN 1 AND 7")
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        boundaries
            .windows(2)
            .map(|w| {
                stmt.query_row(params![w[0], w[1]], |row| row.get(0))
                    .map_err(|e| KError::InternalServerError(e.to_string()))
            })
            .collect()
    }
    pub fn list_snapshot_candidates(
        &self,
        last_item_id: i32,
        limit: usize,
    ) -> Result<Vec<(i32, String)>, KError> {
        common_select_all(
            self.db.clone(),
            "SELECT id, file_path FROM items \
             WHERE id > ?1 AND deleted_at IS NULL \
             AND file_type BETWEEN 1 AND 7 \
             AND (file_type = 7 OR COALESCE(height, 0) >= 360) \
             ORDER BY id LIMIT ?2",
            params![last_item_id, limit as i64],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
    }

    /// Builds a stable manual thumbnail-refresh scope. `upper_item_id` is
    /// deliberately captured at creation time: items created while the job is
    /// running are left for a later refresh instead of changing this job's
    /// target set.
    pub fn create_snapshot_refresh_scope(
        &self,
        start_item_id: Option<i64>,
        end_item_id: Option<i64>,
        created_at_start: Option<i64>,
        created_at_end: Option<i64>,
    ) -> Result<SnapshotRefreshScope, KError> {
        let provisional_scope = SnapshotRefreshScope {
            start_item_id,
            end_item_id,
            created_at_start,
            created_at_end,
            upper_item_id: end_item_id.unwrap_or(i64::MAX),
        };
        let (conditions, values) = Self::snapshot_refresh_conditions(&provisional_scope, None);
        let params: Vec<&dyn ToSql> = values.iter().map(|value| value as &dyn ToSql).collect();
        let upper_item_id = common_select(
            self.db.clone(),
            &format!(
                "SELECT COALESCE(MAX(id), 0) FROM items WHERE {}",
                conditions.join(" AND ")
            ),
            params.as_slice(),
            |row| row.get(0),
        )?;

        Ok(SnapshotRefreshScope {
            upper_item_id,
            ..provisional_scope
        })
    }

    pub fn count_snapshot_refresh_candidates(
        &self,
        scope: &SnapshotRefreshScope,
    ) -> Result<usize, KError> {
        let (conditions, values) = Self::snapshot_refresh_conditions(scope, None);
        let params: Vec<&dyn ToSql> = values.iter().map(|value| value as &dyn ToSql).collect();
        let count: i64 = common_select(
            self.db.clone(),
            &format!(
                "SELECT COUNT(*) FROM items WHERE {}",
                conditions.join(" AND ")
            ),
            params.as_slice(),
            |row| row.get(0),
        )?;
        Ok(count.max(0) as usize)
    }

    pub fn list_snapshot_refresh_candidates(
        &self,
        scope: &SnapshotRefreshScope,
        last_item_id: i64,
        limit: usize,
    ) -> Result<Vec<i64>, KError> {
        let (conditions, mut values) = Self::snapshot_refresh_conditions(scope, Some(last_item_id));
        values.push(limit.max(1) as i64);
        let params: Vec<&dyn ToSql> = values.iter().map(|value| value as &dyn ToSql).collect();
        common_select_all(
            self.db.clone(),
            &format!(
                "SELECT id FROM items WHERE {} ORDER BY id ASC LIMIT ?",
                conditions.join(" AND ")
            ),
            params.as_slice(),
            |row| row.get(0),
        )
    }

    #[cfg(test)]
    pub fn list_item_ids(&self) -> Result<Vec<i32>, KError> {
        common_select_all(
            self.db.clone(),
            "SELECT id FROM items WHERE deleted_at IS NULL ORDER BY id",
            [],
            |row| row.get(0),
        )
    }

    pub fn new(db: DbPool, config: Arc<AppConfig>) -> ItemService {
        Self {
            db,
            config,
            events: EventPublisher::default(),
        }
    }

    pub fn with_events(mut self, events: EventPublisher) -> Self {
        self.events = events;
        self
    }

    fn record_imports_tx(
        &self,
        conn: &rusqlite::Connection,
        operation: Uuid,
        actor: i32,
        items: Vec<ImportedItem>,
    ) -> Result<(), KError> {
        if !self.events.has_subscribers(EventKind::ItemsImported) {
            return Ok(());
        }
        for chunk in items.chunks(256) {
            self.events.record_tx(
                conn,
                operation,
                actor,
                EventPayload::ItemsImported(chunk.to_vec()),
            )?;
        }
        let mut ready = Vec::new();
        for item in &items {
            if item.outcome != ImportOutcome::Created {
                continue;
            }
            let small: bool = conn
                .query_row(
                    "SELECT file_type != 7 AND height > 0 AND height < 360 FROM items WHERE id=?1",
                    [item.item_id],
                    |row| row.get(0),
                )
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            if small {
                ready.push(item.item_id);
            }
        }
        for chunk in ready.chunks(256) {
            self.events.record_tx(
                conn,
                operation,
                actor,
                EventPayload::ThumbnailGenerated(chunk.to_vec()),
            )?;
        }
        Ok(())
    }

    // region: Helper methods

    fn snapshot_refresh_conditions(
        scope: &SnapshotRefreshScope,
        last_item_id: Option<i64>,
    ) -> (Vec<String>, Vec<i64>) {
        let mut conditions = vec![
            "deleted_at IS NULL".to_string(),
            "file_type BETWEEN 1 AND 7".to_string(),
            "(file_type = 7 OR COALESCE(height, 0) >= 360)".to_string(),
            "id <= ?".to_string(),
        ];
        let mut values = vec![scope.upper_item_id];

        if let Some(last_item_id) = last_item_id {
            conditions.push("id > ?".to_string());
            values.push(last_item_id);
        }
        if let Some(start_item_id) = scope.start_item_id {
            conditions.push("id >= ?".to_string());
            values.push(start_item_id);
        }
        if let Some(end_item_id) = scope.end_item_id {
            conditions.push("id <= ?".to_string());
            values.push(end_item_id);
        }
        if let Some(created_at_start) = scope.created_at_start {
            conditions.push("created_at >= ?".to_string());
            values.push(created_at_start);
        }
        if let Some(created_at_end) = scope.created_at_end {
            conditions.push("created_at <= ?".to_string());
            values.push(created_at_end);
        }

        (conditions, values)
    }

    fn required_derivative_tasks(file_type: FileType) -> &'static [ItemDerivativeKind] {
        match file_type {
            FileType::PSD => &[ItemDerivativeKind::Cover, ItemDerivativeKind::Snapshot],
            _ => &[ItemDerivativeKind::Snapshot],
        }
    }

    pub fn snapshot_exists(&self, file_path: &str) -> bool {
        self.snapshot_path(Path::new(file_path)).exists()
    }

    pub(crate) fn snapshot_path(&self, relative_path: &Path) -> PathBuf {
        self.config
            .cache_dir()
            .join("snapshot")
            .join(relative_path.with_extension("png"))
    }

    fn snapshot_target_size(origin_width: i32, origin_height: i32) -> (u32, u32) {
        let target_width = 360u32;
        let target_height =
            ((origin_height as i64 * target_width as i64) / origin_width as i64).max(1) as u32;
        (target_width, target_height)
    }

    fn needs_cover(file_type: FileType) -> bool {
        matches!(file_type, FileType::PSD)
    }

    fn cover_path(&self, relative_path: &Path) -> PathBuf {
        self.config
            .storage_root()
            .join("cover")
            .join(relative_path.with_extension("png"))
    }

    pub(crate) fn source_path(&self, relative_path: &Path) -> PathBuf {
        self.config.data_dir().join(relative_path)
    }

    fn decode_rgb_bytes(
        file_type: FileType,
        source_path: Option<&Path>,
        bytes: &[u8],
    ) -> Result<(Vec<u8>, u32, u32), KError> {
        match file_type {
            FileType::JPEG => {
                let cursor = Cursor::new(bytes);
                let mut decoder = JpegDecoder::new(cursor);
                let pixels = decoder
                    .decode()
                    .map_err(|e| KError::BadRequest(format!("jpeg decode error: {}", e)))?;
                let info = decoder
                    .info()
                    .ok_or_else(|| KError::BadRequest("jpeg info not found".into()))?;
                let rgb = match info.pixel_format {
                    JpegPixelFormat::RGB24 => pixels,
                    JpegPixelFormat::L8 => {
                        let mut out = Vec::with_capacity(pixels.len() * 3);
                        for v in pixels {
                            out.extend_from_slice(&[v, v, v]);
                        }
                        out
                    }
                    _ => {
                        return Err(KError::BadRequest("unsupported jpeg pixel format".into()));
                    }
                };
                Ok((rgb, info.width as u32, info.height as u32))
            }
            FileType::PSD => {
                let psd = Psd::from_bytes(bytes)
                    .map_err(|e| KError::BadRequest(format!("psd decode error: {}", e)))?;
                let rgba = psd.rgba();
                let mut rgb = Vec::with_capacity((rgba.len() / 4) * 3);
                for chunk in rgba.chunks_exact(4) {
                    let alpha = chunk[3] as u32;
                    let inv_alpha = 255 - alpha;
                    let r = ((chunk[0] as u32 * alpha) + (255 * inv_alpha) + 127) / 255;
                    let g = ((chunk[1] as u32 * alpha) + (255 * inv_alpha) + 127) / 255;
                    let b = ((chunk[2] as u32 * alpha) + (255 * inv_alpha) + 127) / 255;
                    rgb.push(r as u8);
                    rgb.push(g as u8);
                    rgb.push(b as u8);
                }
                Ok((rgb, psd.width(), psd.height()))
            }
            _ => {
                let image = if let Some(path) = source_path {
                    ImageReader::open(path)
                        .map_err(|e| KError::BadGateway(format!("open image error: {}", e)))?
                        .decode()
                        .map_err(|e| KError::BadRequest(format!("image decode error: {}", e)))?
                } else {
                    ImageReader::new(Cursor::new(bytes))
                        .with_guessed_format()
                        .and_then(|reader| {
                            reader
                                .decode()
                                .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
                        })
                        .map_err(|e| KError::BadRequest(format!("image decode error: {}", e)))?
                };
                let rgb = image.to_rgb8();
                let w = rgb.width();
                let h = rgb.height();
                Ok((rgb.into_raw(), w, h))
            }
        }
    }

    fn generate_cover_file(
        file_type: FileType,
        bytes: &[u8],
        cover_path: &Path,
    ) -> Result<(), KError> {
        let (rgb, width, height) = Self::decode_rgb_bytes(file_type, None, bytes)?;
        if let Some(parent) = cover_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let tmp_path = cover_path.with_extension(format!("png.{}.tmp", Uuid::new_v4()));
        let mut output = fs::File::create(&tmp_path)?;
        let encoder = PngEncoder::new(&mut output);
        encoder
            .write_image(&rgb, width, height, ColorType::Rgb8.into())
            .map_err(|e| KError::BadGateway(format!("encode cover error: {}", e)))?;
        output.sync_all()?;
        fs::rename(&tmp_path, cover_path)?;
        Ok(())
    }

    fn ensure_cover_file(
        file_type: FileType,
        source_path: &Path,
        cover_path: &Path,
        force: bool,
    ) -> Result<(), KError> {
        if !force && cover_path.exists() {
            return Ok(());
        }

        let bytes = fs::read(source_path)?;
        Self::generate_cover_file(file_type, &bytes, cover_path)
    }

    fn process_derivative_task(
        config: &AppConfig,
        task: &ItemDerivativeTask,
        force: bool,
    ) -> Result<(), KError> {
        let relative_path = task.key.relative_path.as_path();
        let source_path = config.data_dir().join(relative_path);

        match task.key.kind {
            ItemDerivativeKind::Cover => {
                let cover_path = config
                    .storage_root()
                    .join("cover")
                    .join(relative_path.with_extension("png"));
                Self::ensure_cover_file(task.file_type, &source_path, &cover_path, force)
            }
            ItemDerivativeKind::Snapshot => {
                let snapshot_path = config
                    .cache_dir()
                    .join("snapshot")
                    .join(relative_path.with_extension("png"));
                if !force && snapshot_path.exists() {
                    return Ok(());
                }

                if task.file_type != FileType::PSD && task.origin_height < 360 {
                    return Ok(());
                }

                if task.file_type == FileType::PSD {
                    let cover_path = config
                        .storage_root()
                        .join("cover")
                        .join(relative_path.with_extension("png"));
                    Self::ensure_cover_file(task.file_type, &source_path, &cover_path, force)?;
                }

                Self::generate_snapshot_file(
                    task.file_type,
                    &source_path,
                    &snapshot_path,
                    task.origin_width,
                    task.origin_height,
                )
            }
        }
    }

    /// 按指定时间生成文件存储路径（不包括 data 根目录）
    fn generate_file_path_at(&self, dt: DateTime<Local>, file_name: &str) -> PathBuf {
        PathBuf::from(dt.format("%Y/%m/%d").to_string()).join(file_name)
    }

    fn next_file_sequence(
        &self,
        tx: &rusqlite::Transaction<'_>,
        dt: DateTime<Local>,
    ) -> Result<u64, KError> {
        let directory = dt.format("%Y/%m/%d").to_string();
        let date = dt.format("%Y-%m-%d");
        let name_prefix = format!("{date} ");
        let mut last_sequence = 0;
        let mut include_name = |name: &Path| {
            if let Some(sequence) = name
                .file_stem()
                .and_then(|stem| stem.to_str())
                .and_then(|stem| stem.strip_prefix(&name_prefix))
                .and_then(|suffix| suffix.parse::<u64>().ok())
            {
                last_sequence = last_sequence.max(sequence);
            }
        };

        // Reserve numbers from indexed paths, including items in the trash
        // and items whose files are missing.
        let mut statement = tx
            .prepare("SELECT file_path FROM items WHERE file_path >= ?1 AND file_path < ?2")
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        let mut rows = statement
            .query(params![
                format!("{directory}/{name_prefix}"),
                format!("{directory}/{date}!")
            ])
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        while let Some(row) = rows
            .next()
            .map_err(|error| KError::InternalServerError(error.to_string()))?
        {
            let path: String = row
                .get(0)
                .map_err(|error| KError::InternalServerError(error.to_string()))?;
            include_name(Path::new(&path));
        }

        // Include files without an index entry and share the same sequence
        // across formats so derived files with a .png extension stay distinct.
        match fs::read_dir(self.config.data_dir().join(directory)) {
            Ok(entries) => {
                for entry in entries {
                    include_name(Path::new(&entry?.file_name()));
                }
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
        last_sequence
            .checked_add(1)
            .ok_or_else(|| KError::InternalServerError("File sequence exhausted".into()))
    }

    fn sequence_file_name(dt: DateTime<Local>, sequence: u64) -> String {
        format!("{} {sequence:03}", dt.format("%Y-%m-%d"))
    }

    fn write_new_file(&self, bytes: &[u8], relative_path: &Path) -> Result<i64, KError> {
        let full_path = self.source_path(relative_path);
        if let Some(parent) = full_path.parent() {
            fs::create_dir_all(parent)?;
        }
        let mut file = fs::File::create_new(&full_path)?;
        if let Err(error) = file.write_all(bytes) {
            drop(file);
            let _ = fs::remove_file(full_path);
            return Err(error.into());
        }
        Ok(bytes.len() as i64)
    }

    /// 计算文件 hash
    fn calculate_hash(&self, bytes: &[u8]) -> String {
        let mut hasher = Sha256::new();
        hasher.update(bytes);
        format!("{:x}", hasher.finalize())
    }

    /// source_url 转 JSON
    fn serialize_source_url(&self, urls: Option<&Vec<SourceUrl>>) -> Result<String, KError> {
        match urls {
            Some(v) => Ok(serde_json::to_string(v)?),
            None => Ok("[]".to_string()),
        }
    }

    fn restore_item_by_hash(
        &self,
        hash: &str,
        incoming_source_urls: Option<&[SourceUrl]>,
        actor: i32,
    ) -> Result<Option<i64>, KError> {
        let mut db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {e}")))?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {e}")))?;
        let matched = tx
            .query_row(
                "SELECT id, deleted_at, source_url FROM items WHERE hash = ?1",
                [hash],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, Option<String>>(2)?
                            .unwrap_or_else(|| "[]".to_string()),
                    ))
                },
            )
            .optional()
            .map_err(|e| {
                KError::InternalServerError(format!("Find duplicate media failed: {e}"))
            })?;

        let Some((item_id, deleted_at, existing_source_url)) = matched else {
            return Ok(None);
        };

        let merged_source_url = if let Some(incoming) = incoming_source_urls {
            let mut sources: Vec<SourceUrl> =
                serde_json::from_str(&existing_source_url).unwrap_or_default();
            let original_len = sources.len();
            for source in incoming {
                if !sources.iter().any(|existing| existing.url == source.url) {
                    sources.push(source.clone());
                }
            }
            if sources.len() != original_len {
                Some(serde_json::to_string(&sources)?)
            } else {
                None
            }
        } else {
            None
        };

        if deleted_at.is_some() || merged_source_url.is_some() {
            tx.execute(
                "UPDATE items SET deleted_at = NULL, deleted_by = NULL, source_url = ?1, updated_at = ?2 WHERE id = ?3",
                params![
                    merged_source_url.unwrap_or(existing_source_url),
                    Utc::now().timestamp(),
                    item_id
                ],
            )
            .map_err(|e| KError::InternalServerError(format!("Update duplicate media failed: {e}")))?;
        }
        self.record_imports_tx(
            &tx,
            Uuid::new_v4(),
            actor,
            vec![ImportedItem {
                item_id,
                outcome: if deleted_at.is_some() {
                    ImportOutcome::Restored
                } else {
                    ImportOutcome::Reused
                },
            }],
        )?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {e}")))?;
        self.events.wake();
        Ok(Some(item_id))
    }

    /// 获取文件类型
    fn detect_file_type(&self, bytes: &[u8]) -> FileType {
        FileType::from_bytes(bytes)
    }

    /// 读取宽高、时长等，返回 (width, height, duration)
    fn analyze_file(&self, bytes: &[u8], file_type: FileType) -> Result<(u32, u32, i64), KError> {
        // 根据类型解析
        match file_type.kind() {
            FileKind::IMAGE => {
                if file_type == FileType::PSD {
                    let psd = Psd::from_bytes(bytes)
                        .map_err(|e| KError::BadRequest(format!("psd decode error: {}", e)))?;
                    return Ok((psd.width(), psd.height(), 0));
                }

                // 用 image crate 解码获取尺寸
                match ImageReader::new(Cursor::new(bytes))
                    .with_guessed_format()
                    .and_then(|reader| {
                        reader
                            .decode()
                            .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))
                    }) {
                    Ok(img) => Ok((img.width(), img.height(), 0)),
                    Err(_) => Err(KError::BadRequest("image decode error".into())),
                }
            }
            FileKind::VIDEO => {
                // 视频暂时先忽略，后续补偿
                Ok((0, 0, 0))
            }
            _ => Err(KError::BadRequest("decode type error".into())),
        }
    }

    fn local_day_start_ts(&self, year: i32, month: u32, day: u32) -> Result<i64, KError> {
        match Local.with_ymd_and_hms(year, month, day, 0, 0, 0) {
            LocalResult::Single(dt) => Ok(dt.timestamp()),
            _ => Err(KError::BadRequest("invalid file date path".into())),
        }
    }

    fn find_item_created_at_by_name_in_day(
        &self,
        name: &str,
        day_start_ts: i64,
    ) -> Result<Option<i64>, KError> {
        let day_end_ts = day_start_ts + 86400;
        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let mut statement = db
            .prepare(
                r#"
                SELECT created_at
                FROM items
                WHERE name = ?1
                  AND created_at >= ?2
                  AND created_at < ?3
                ORDER BY id ASC
                LIMIT 1
                "#,
            )
            .map_err(|e| KError::InternalServerError(format!("Error prepare sql: {}", e)))?;
        match statement.query_row(params![name, day_start_ts, day_end_ts], |row| row.get(0)) {
            Ok(ts) => Ok(Some(ts)),
            Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
            Err(e) => Err(KError::InternalServerError(format!(
                "Error querying: {}",
                e
            ))),
        }
    }

    fn infer_reimport_timestamp(&self, file_path: &Path) -> Result<(String, i64), KError> {
        let stem = file_path
            .file_stem()
            .and_then(|value| value.to_str())
            .map(|value| value.trim().to_string())
            .filter(|value| !value.is_empty())
            .ok_or_else(|| KError::BadRequest("invalid reimport file name".into()))?;

        let parent = file_path
            .parent()
            .ok_or_else(|| KError::BadRequest("invalid reimport file path".into()))?;
        let day = parent
            .file_name()
            .and_then(|value| value.to_str())
            .ok_or_else(|| KError::BadRequest("invalid reimport file day".into()))?
            .parse::<u32>()
            .map_err(|_| KError::BadRequest("invalid reimport file day".into()))?;
        let month = parent
            .parent()
            .and_then(|value| value.file_name())
            .and_then(|value| value.to_str())
            .ok_or_else(|| KError::BadRequest("invalid reimport file month".into()))?
            .parse::<u32>()
            .map_err(|_| KError::BadRequest("invalid reimport file month".into()))?;
        let year = parent
            .parent()
            .and_then(|value| value.parent())
            .and_then(|value| value.file_name())
            .and_then(|value| value.to_str())
            .ok_or_else(|| KError::BadRequest("invalid reimport file year".into()))?
            .parse::<i32>()
            .map_err(|_| KError::BadRequest("invalid reimport file year".into()))?;

        let day_start_ts = self.local_day_start_ts(year, month, day)?;
        let date_prefix = format!("{:04}-{:02}-{:02}", year, month, day);

        let mut created_at_ts = day_start_ts;
        if let Some(sequence_raw) = stem.strip_prefix(&(date_prefix.clone() + " ")) {
            if let Ok(sequence) = sequence_raw.parse::<i32>() {
                if sequence > 1 {
                    let prev_name = format!("{} {:03}", date_prefix, sequence - 1);
                    if let Some(prev_created_at) =
                        self.find_item_created_at_by_name_in_day(&prev_name, day_start_ts)?
                    {
                        created_at_ts = prev_created_at + 1;
                        return Ok((stem, created_at_ts));
                    }
                }

                let next_name = format!("{} {:03}", date_prefix, sequence + 1);
                if let Some(next_created_at) =
                    self.find_item_created_at_by_name_in_day(&next_name, day_start_ts)?
                {
                    created_at_ts = next_created_at - 1;
                    if created_at_ts < day_start_ts {
                        created_at_ts = day_start_ts;
                    }
                }
            }
        }

        Ok((stem, created_at_ts))
    }

    fn reimport_file_from_path(&self, file_path: &Path, creator: i32) -> Result<bool, KError> {
        let bytes = fs::read(file_path)?;
        let file_type = self.detect_file_type(&bytes);
        if file_type == FileType::UNKNOWN {
            return Ok(false);
        }

        let (name, timestamp) = self.infer_reimport_timestamp(file_path)?;
        self.insert_with_source_url_return_id_at(
            &bytes,
            creator,
            Some(&name),
            None,
            timestamp,
            timestamp,
        )?;
        fs::remove_file(file_path)?;
        Ok(true)
    }

    fn get_item_by_id_tx(tx: &rusqlite::Transaction<'_>, item_id: i64) -> Result<Item, KError> {
        tx.query_row(
            "SELECT * FROM items WHERE id = ?1 AND deleted_at IS NULL",
            params![item_id],
            Item::from,
        )
        .map_err(|_| KError::BadRequest("Item not found".into()))
    }

    fn ensure_image_item(item: &Item) -> Result<(), KError> {
        if item.file_type.kind() != FileKind::IMAGE {
            return Err(KError::BadRequest("Only image items can be grouped".into()));
        }
        Ok(())
    }

    fn resolve_diff_cover_id(item: &Item) -> Option<i64> {
        match item.diff_cover_id {
            Some(diff_cover_id) if diff_cover_id == item.id => Some(item.id),
            Some(diff_cover_id) => Some(diff_cover_id),
            None => None,
        }
    }

    fn validate_cover_item(item: &Item) -> Result<(), KError> {
        if item.diff_cover_id != Some(item.id) {
            return Err(KError::BadRequest("Target item is not a diff cover".into()));
        }
        Ok(())
    }

    fn select_group_replacement_item_id(
        tx: &rusqlite::Transaction<'_>,
        cover_item_id: i64,
        exclude_item_id: i64,
    ) -> Result<Option<i64>, KError> {
        let mut stmt = tx
            .prepare(
                r#"
                SELECT id
                FROM items
                WHERE diff_cover_id = ?1
                  AND id != ?2
                  AND deleted_at IS NULL
                ORDER BY (id = diff_cover_id) DESC, diff_position, id
                "#,
            )
            .map_err(|e| KError::InternalServerError(format!("Error prepare sql: {}", e)))?;
        let ids = stmt
            .query_map(params![cover_item_id, exclude_item_id], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(|e| KError::InternalServerError(format!("Error querying: {}", e)))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| KError::InternalServerError(format!("Error mapping row: {}", e)))?;
        if ids.len() >= 2 {
            Ok(ids.first().copied())
        } else {
            Ok(None)
        }
    }

    fn reassign_diff_group_cover(
        tx: &rusqlite::Transaction<'_>,
        current_cover_item_id: i64,
        new_cover_item_id: i64,
    ) -> Result<(), KError> {
        let mut ids = Self::group_ids(tx, current_cover_item_id)?;
        ids.retain(|id| *id != new_cover_item_id);
        ids.insert(0, new_cover_item_id);
        Self::write_group_order(tx, new_cover_item_id, &ids)
    }

    fn dissolve_diff_group(
        tx: &rusqlite::Transaction<'_>,
        cover_item_id: i64,
    ) -> Result<(), KError> {
        tx.execute(
            "UPDATE items SET diff_cover_id = NULL, diff_position = NULL WHERE diff_cover_id = ?1 AND deleted_at IS NULL",
            params![cover_item_id],
        )
        .map_err(|e| KError::InternalServerError(format!("Dissolve diff group error: {}", e)))?;
        Ok(())
    }

    // endregion: Helper methods

    // region: Insert methods

    /// 私有统一方法
    fn insert_internal(
        &self,
        bytes: &[u8],
        creator: i32,
        name: Option<&str>,
        source_url: Option<&Vec<SourceUrl>>,
    ) -> Result<(), KError> {
        let now = Utc::now().timestamp();
        self.insert_with_source_url_return_id_at(bytes, creator, name, source_url, now, now)
            .map(|_| ())
    }

    /// 只提供 bytes 和 creator
    pub fn insert_from_bytes(&self, bytes: &[u8], creator: i32) -> Result<(), KError> {
        self.insert_internal(bytes, creator, None, None)
    }

    #[cfg(test)]
    pub fn insert_from_bytes_with_source_url(
        &self,
        bytes: &[u8],
        creator: i32,
        source_url: Vec<SourceUrl>,
    ) -> Result<i64, KError> {
        let now = Utc::now().timestamp();
        self.insert_with_source_url_return_id_at(bytes, creator, None, Some(&source_url), now, now)
    }

    pub fn insert_with_source_url_return_id_at(
        &self,
        bytes: &[u8],
        creator: i32,
        name: Option<&str>,
        source_url: Option<&Vec<SourceUrl>>,
        created_at_ts: i64,
        updated_at_ts: i64,
    ) -> Result<i64, KError> {
        let file_type = self.detect_file_type(bytes);
        let hash = self.calculate_hash(bytes);
        if let Some(item_id) =
            self.restore_item_by_hash(&hash, source_url.map(Vec::as_slice), creator)?
        {
            return Ok(item_id);
        }
        let dt = Local
            .timestamp_opt(created_at_ts, 0)
            .single()
            .unwrap_or_else(|| Local::now());
        let (width, height, duration) = self.analyze_file(bytes, file_type)?;
        let source_url_json = self.serialize_source_url(source_url)?;

        let mut db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {e}")))?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {e}")))?;
        let path_for = |stem: &str| {
            self.generate_file_path_at(dt, &format!("{stem}.{}", file_type.extension()))
        };
        let next_stem = || -> Result<String, KError> {
            Ok(Self::sequence_file_name(
                dt,
                self.next_file_sequence(&tx, dt)?,
            ))
        };
        let (name, relative_path) = match name {
            Some(name) => {
                let preferred = path_for(name);
                let indexed: bool = tx
                    .query_row(
                        "SELECT EXISTS(SELECT 1 FROM items WHERE file_path = ?1)",
                        [preferred.to_string_lossy()],
                        |row| row.get(0),
                    )
                    .map_err(|error| KError::InternalServerError(error.to_string()))?;
                let path = if indexed || self.source_path(&preferred).try_exists()? {
                    path_for(&next_stem()?)
                } else {
                    preferred
                };
                (name.to_string(), path)
            }
            None => {
                let name = next_stem()?;
                let path = path_for(&name);
                (name, path)
            }
        };
        let file_size = self.write_new_file(bytes, &relative_path)?;
        let result = (|| {
            let mut statement = tx
                .prepare(
                    r#"
                    INSERT INTO items (
                        name, created_at, updated_at, source_url,
                        width, height, duration, file_type,
                        file_path, file_size, creator, hash
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                    "#,
                )
                .map_err(|e| KError::InternalServerError(format!("Error prepare sql: {}", e)))?;
            statement
                .execute((
                    name,
                    created_at_ts,
                    updated_at_ts,
                    source_url_json,
                    if width == 0 { None } else { Some(width) },
                    if height == 0 { None } else { Some(height) },
                    if duration == 0 { None } else { Some(duration) },
                    file_type as i32,
                    relative_path.to_string_lossy().to_string(),
                    file_size,
                    creator,
                    hash,
                ))
                .map_err(|e| KError::InternalServerError(format!("Error execute: {}", e)))?;

            let item_id = tx.last_insert_rowid();
            drop(statement);
            self.record_imports_tx(
                &tx,
                Uuid::new_v4(),
                creator,
                vec![ImportedItem {
                    item_id,
                    outcome: ImportOutcome::Created,
                }],
            )?;
            tx.commit()
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            self.events.wake();
            Ok(item_id)
        })();
        if result.is_err() {
            let _ = fs::remove_file(self.source_path(&relative_path));
        }
        result
    }

    pub fn reimport_unsupported_files_batch(
        &self,
        year: i32,
        month: Option<u32>,
        day: Option<u32>,
        creator: i32,
        start_index: usize,
        batch_size: usize,
        should_abort: impl Fn() -> bool,
        should_yield: impl Fn() -> bool,
    ) -> Result<(ReimportUnsupportedStats, usize, usize, bool), KError> {
        let mut root = self.config.data_dir().join(format!("{:04}", year));
        if let Some(month) = month {
            root = root.join(format!("{:02}", month));
        }
        if let Some(day) = day {
            root = root.join(format!("{:02}", day));
        }
        if !root.exists() {
            return Err(KError::BadRequest("scan path not found".into()));
        }

        let mut files = Vec::new();
        let mut stack = vec![root];
        while let Some(dir) = stack.pop() {
            for entry in fs::read_dir(dir)? {
                let entry = entry?;
                let path = entry.path();
                if entry.file_type()?.is_dir() {
                    stack.push(path);
                } else if path
                    .extension()
                    .and_then(|v| v.to_str())
                    .map(|v| v.eq_ignore_ascii_case("bin"))
                    .unwrap_or(false)
                {
                    files.push(path);
                }
            }
        }
        files.sort();
        let total = files.len();
        let end = total.min(start_index.saturating_add(batch_size));
        let mut stats = ReimportUnsupportedStats::default();
        for path in files
            .into_iter()
            .skip(start_index)
            .take(end.saturating_sub(start_index))
        {
            if should_yield() {
                break;
            }
            if should_abort() {
                return Err(KError::BadRequest("Job cancelled".into()));
            }
            stats.scanned += 1;
            match self.reimport_file_from_path(&path, creator) {
                Ok(true) => stats.reimported += 1,
                Ok(false) => {}
                Err(err) => stats.errors.push(format!("{}: {:?}", path.display(), err)),
            }
        }
        let retained_processed = stats.scanned.saturating_sub(stats.reimported);
        let next_index = start_index.saturating_add(retained_processed);
        let remaining_total = total.saturating_sub(stats.reimported);
        Ok((stats, next_index, total, next_index >= remaining_total))
    }

    pub fn generate_item_derivatives(&self, item_id: i32) -> Result<(), KError> {
        self.generate_item_derivatives_with_mode(item_id as i64, false)
    }

    /// Rebuilds existing derivatives rather than treating their presence as a
    /// cache hit. This is reserved for the explicit manual refresh job.
    pub fn refresh_item_derivatives(&self, item_id: i64) -> Result<(), KError> {
        self.generate_item_derivatives_with_mode(item_id, true)
    }

    fn generate_item_derivatives_with_mode(&self, item_id: i64, force: bool) -> Result<(), KError> {
        let item = self.get_item_by_id(item_id)?;
        let file_type = item.file_type;
        let width = item
            .width
            .filter(|v| *v > 0)
            .ok_or_else(|| KError::BadRequest("image width not found in db".into()))?;
        let height = item
            .height
            .filter(|v| *v > 0)
            .ok_or_else(|| KError::BadRequest("image height not found in db".into()))?;
        for kind in Self::required_derivative_tasks(file_type) {
            Self::process_derivative_task(
                &self.config,
                &ItemDerivativeTask {
                    key: ItemDerivativeTaskKey {
                        relative_path: PathBuf::from(&item.file_path),
                        kind: *kind,
                    },
                    file_type,
                    origin_width: width,
                    origin_height: height,
                },
                force,
            )?;
        }
        if !self.snapshot_exists(&item.file_path) {
            return Ok(());
        }
        // Wake deferred analysis without scheduling an extra job or changing its interval.
        self.db.get().map_err(|e|e.to_string())?.execute(
            "UPDATE item_fingerprints SET retry_at=0,attempts=0 WHERE item_id=? AND fingerprint IS NULL AND retry_at>0",
            [item_id],
        )?;
        if self.events.has_subscribers(EventKind::ThumbnailGenerated) {
            let mut conn = self
                .db
                .get()
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            let tx = conn
                .transaction()
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            self.events.record_tx(
                &tx,
                Uuid::new_v4(),
                item.creator,
                EventPayload::ThumbnailGenerated(vec![item_id]),
            )?;
            tx.commit()
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            self.events.wake();
        }
        Ok(())
    }

    // endregion: Insert methods

    // region: Query methods

    /// 分页获取项目列表，支持按时间排序、文件类型过滤、文件种类过滤和时间范围过滤
    pub fn get_items_paginated(
        &self,
        page: i32,
        page_size: i32,
        order_by_time: OrderByTime,
        file_type_filter: Option<FileType>,
        file_kind_filter: Option<FileKind>,
        tag_ids_filter: Option<Vec<i64>>,
        start_time: Option<i64>,
        end_time: Option<i64>,
    ) -> Result<Vec<Item>, KError> {
        let offset = (page - 1) * page_size;
        let order_sql = match order_by_time {
            OrderByTime::Asc => "ORDER BY created_at ASC, id ASC",
            OrderByTime::Desc => "ORDER BY created_at DESC, id ASC",
        };

        // 构建基础查询
        let mut sql = String::from("SELECT * FROM items");
        let mut conditions = vec!["deleted_at IS NULL".to_string()];
        let mut params = Vec::<i64>::new();

        // 添加文件类型过滤条件
        if let Some(file_type) = file_type_filter {
            conditions.push("file_type = ?".to_string());
            params.push(file_type as i32 as i64);
        }

        // 添加文件种类过滤条件
        if let Some(file_kind) = file_kind_filter {
            match file_kind {
                FileKind::IMAGE => {
                    conditions.push("file_type != 0 AND (file_type >> 24) = ?".to_string());
                    params.push(FileKind::IMAGE as i32 as i64);
                }
                FileKind::VIDEO => {
                    conditions.push("(file_type >> 24) = ?".to_string());
                    params.push(FileKind::VIDEO as i32 as i64);
                }
                FileKind::UNKNOWN => conditions.push("file_type = 0".to_string()),
            }
        }

        // 添加 tag 过滤条件（多 tag 使用 OR 逻辑）
        if let Some(tag_ids) = tag_ids_filter {
            if !tag_ids.is_empty() {
                let placeholders = std::iter::repeat_n("?", tag_ids.len())
                    .collect::<Vec<_>>()
                    .join(",");
                conditions.push(format!(
                    "EXISTS (
                        SELECT 1
                        FROM item_tags it
                        INNER JOIN tags t ON t.id = it.tag_id
                        WHERE it.item_id = items.id
                        AND t.is_delete = 0
                        AND it.tag_id IN ({})
                    )",
                    placeholders
                ));
                params.extend(tag_ids);
            }
        }

        // 添加时间范围过滤条件
        if let Some(start) = start_time {
            conditions.push("created_at >= ?".to_string());
            params.push(start);
        }
        if let Some(end) = end_time {
            conditions.push("created_at <= ?".to_string());
            params.push(end);
        }

        conditions.push("(diff_cover_id IS NULL OR diff_cover_id = id)".to_string());

        // 添加 WHERE 子句
        if !conditions.is_empty() {
            sql.push_str(&format!(" WHERE {}", conditions.join(" AND ")));
        }

        // 添加排序和分页
        sql.push_str(&format!(" {} LIMIT ? OFFSET ?", order_sql));

        // 将分页参数添加到参数列表末尾
        params.push(page_size as i64);
        params.push(offset as i64);

        // 使用动态参数
        let params_ref: Vec<&dyn ToSql> = params.iter().map(|p| p as &dyn ToSql).collect();
        common_select_all(self.db.clone(), &sql, params_ref.as_slice(), Item::from)
    }

    pub fn get_item_by_id(&self, item_id: i64) -> Result<Item, KError> {
        let item_exists: i64 = common_select(
            self.db.clone(),
            "SELECT COUNT(*) FROM items WHERE id = ?1 AND deleted_at IS NULL",
            [item_id],
            |row| row.get(0),
        )?;
        if item_exists == 0 {
            return Err(KError::BadRequest("Item not found".into()));
        }

        common_select(
            self.db.clone(),
            "SELECT * FROM items WHERE id = ?1 AND deleted_at IS NULL",
            [item_id],
            Item::from,
        )
    }

    pub fn get_diff_group_items(&self, item_id: i64) -> Result<Vec<DiffGroupMember>, KError> {
        Ok(self
            .get_diff_group_items_raw(item_id)?
            .into_iter()
            .map(DiffGroupMember::from)
            .collect())
    }

    pub fn get_diff_group_items_raw(&self, item_id: i64) -> Result<Vec<Item>, KError> {
        let item = self.get_item_by_id(item_id)?;
        let Some(diff_cover_id) = Self::resolve_diff_cover_id(&item) else {
            return Ok(Vec::new());
        };

        let mut group_items = common_select_all(
            self.db.clone(),
            "SELECT * FROM items WHERE diff_cover_id = ?1 AND deleted_at IS NULL ORDER BY (id = diff_cover_id) DESC, diff_position, id",
            [diff_cover_id],
            Item::from,
        )?;

        if diff_cover_id == item.id && !group_items.iter().any(|member| member.id == item.id) {
            group_items.push(item);
        }

        Ok(group_items)
    }

    pub fn update_item_name(&self, item_id: i64, name: &str) -> Result<(), KError> {
        let item_exists: i64 = common_select(
            self.db.clone(),
            "SELECT COUNT(*) FROM items WHERE id = ?1 AND deleted_at IS NULL",
            [item_id],
            |row| row.get(0),
        )?;
        if item_exists == 0 {
            return Err(KError::BadRequest("Item not found".into()));
        }

        let now_ts = Utc::now().timestamp();
        common_insert(
            self.db.clone(),
            "UPDATE items SET name = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
            (name, now_ts, item_id),
        )
    }

    pub fn update_item_source_url(
        &self,
        item_id: i64,
        source_url: Option<&Vec<SourceUrl>>,
    ) -> Result<(), KError> {
        let item_exists: i64 = common_select(
            self.db.clone(),
            "SELECT COUNT(*) FROM items WHERE id = ?1 AND deleted_at IS NULL",
            [item_id],
            |row| row.get(0),
        )?;
        if item_exists == 0 {
            return Err(KError::BadRequest("Item not found".into()));
        }

        let source_url_json = self.serialize_source_url(source_url)?;
        let now_ts = Utc::now().timestamp();
        common_insert(
            self.db.clone(),
            "UPDATE items SET source_url = ?1, updated_at = ?2 WHERE id = ?3 AND deleted_at IS NULL",
            (source_url_json, now_ts, item_id),
        )
    }

    pub fn create_diff_group(&self, cover_item_id: i64, item_ids: &[i64]) -> Result<(), KError> {
        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {e}")))?;
        let tx = db
            .unchecked_transaction()
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {e}")))?;
        Self::create_diff_group_tx(&tx, cover_item_id, item_ids)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {e}")))?;
        Ok(())
    }

    pub fn merge_diff_groups(
        &self,
        cover_item_id: i64,
        group_cover_ids: &[i64],
        item_ids: &[i64],
    ) -> Result<(), KError> {
        let covers: std::collections::BTreeSet<_> = group_cover_ids.iter().copied().collect();
        let extras: std::collections::BTreeSet<_> = item_ids.iter().copied().collect();
        if covers.len() < 2 || !covers.contains(&cover_item_id) {
            return Err(KError::BadRequest(
                "请选择至少两个差分组，并从其中选择共同首图".into(),
            ));
        }
        let mut db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let mut members = Vec::new();
        for cover in
            std::iter::once(&cover_item_id).chain(covers.iter().filter(|id| **id != cover_item_id))
        {
            let item = Self::get_item_by_id_tx(&tx, *cover)?;
            Self::ensure_image_item(&item)?;
            if item.diff_cover_id != Some(*cover) {
                return Err(KError::Conflict(
                    "差分组首图已变化，请刷新后重新选择".into(),
                ));
            }
            let mut statement = tx
                .prepare("SELECT * FROM items WHERE diff_cover_id = ?1 AND deleted_at IS NULL ORDER BY (id = diff_cover_id) DESC, diff_position, id")
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            let group = statement
                .query_map([cover], Item::from)
                .map_err(|e| KError::InternalServerError(e.to_string()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            if group.len() < 2 {
                return Err(KError::Conflict(
                    "差分组成员已变化，请刷新后重新选择".into(),
                ));
            }
            for member in group {
                Self::ensure_image_item(&member)?;
                members.push(member.id);
            }
        }
        for id in extras {
            let item = Self::get_item_by_id_tx(&tx, id)?;
            Self::ensure_image_item(&item)?;
            if item.diff_cover_id.is_some() {
                return Err(KError::Conflict(
                    "所选普通图片已加入差分组，请刷新后重新选择".into(),
                ));
            }
            members.push(id);
        }
        Self::write_group_order(&tx, cover_item_id, &members)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        Ok(())
    }

    fn create_diff_group_tx(
        tx: &rusqlite::Transaction<'_>,
        cover_item_id: i64,
        item_ids: &[i64],
    ) -> Result<(), KError> {
        let mut item_ids = item_ids.to_vec();
        let mut seen = std::collections::BTreeSet::new();
        item_ids.retain(|id| seen.insert(*id));
        if item_ids.len() < 2 {
            return Err(KError::BadRequest(
                "Diff group requires at least two items".into(),
            ));
        }
        if !item_ids.contains(&cover_item_id) {
            return Err(KError::BadRequest(
                "cover_item_id must be included in item_ids".into(),
            ));
        }

        for item_id in &item_ids {
            let item = Self::get_item_by_id_tx(tx, *item_id)?;
            Self::ensure_image_item(&item)?;
            if item.diff_cover_id.is_some() {
                return Err(KError::BadRequest(format!(
                    "Item {} already belongs to a diff group",
                    item.id
                )));
            }
        }

        item_ids.retain(|id| *id != cover_item_id);
        item_ids.insert(0, cover_item_id);
        Self::write_group_order(tx, cover_item_id, &item_ids)
    }

    fn write_group_order(
        tx: &rusqlite::Transaction<'_>,
        cover: i64,
        ids: &[i64],
    ) -> Result<(), KError> {
        let mut stmt = tx.prepare("UPDATE items SET diff_cover_id = ?1, diff_position = ?2 WHERE id = ?3 AND deleted_at IS NULL")
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        for (position, id) in ids.iter().enumerate() {
            stmt.execute(params![cover, position, id])
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
        }
        Ok(())
    }

    fn group_ids(tx: &rusqlite::Transaction<'_>, cover: i64) -> Result<Vec<i64>, KError> {
        let mut stmt = tx.prepare("SELECT id FROM items WHERE diff_cover_id = ?1 AND deleted_at IS NULL ORDER BY (id = diff_cover_id) DESC, diff_position, id")
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        stmt.query_map([cover], |row| row.get(0))
            .and_then(|rows| rows.collect())
            .map_err(|e| KError::InternalServerError(e.to_string()))
    }

    pub fn reorder_diff_group(
        &self,
        cover: i64,
        expected: &[i64],
        ids: &[i64],
    ) -> Result<(), KError> {
        let mut db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let current = Self::group_ids(&tx, cover)?;
        if current.first() != Some(&cover) || current != expected {
            return Err(KError::Conflict("差分组已变化，请刷新后重试".into()));
        }
        let members: std::collections::BTreeSet<_> = current.iter().collect();
        if ids.first() != Some(&cover)
            || ids.len() != current.len()
            || ids.iter().collect::<std::collections::BTreeSet<_>>() != members
        {
            return Err(KError::BadRequest("须保留首图并提交全部组员各一次".into()));
        }
        Self::write_group_order(&tx, cover, ids)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(e.to_string()))
    }

    fn append_group_member(
        tx: &rusqlite::Transaction<'_>,
        cover: i64,
        item: i64,
    ) -> Result<(), KError> {
        tx.execute("UPDATE items SET diff_cover_id = ?1, diff_position = (SELECT COALESCE(MAX(diff_position), 0) + 1 FROM items WHERE diff_cover_id = ?1 AND deleted_at IS NULL) WHERE id = ?2 AND diff_cover_id IS NULL AND deleted_at IS NULL", params![cover, item])
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        Ok(())
    }

    /// Commits all selected media, source references, grouping and the Intake
    /// result in one SQLite transaction. File contents are prepared beforehand
    /// and moved to their final paths only for newly inserted items.
    pub fn import_approved_intake(
        &self,
        intake_id: i64,
        selected_paths: &[(usize, PathBuf)],
    ) -> Result<(), KError> {
        let mut prepared = Vec::with_capacity(selected_paths.len());
        let now = Local::now();
        let prepare_result = (|| -> Result<(), KError> {
            for (index, path) in selected_paths {
                let bytes = fs::read(path)?;
                let file_type = self.detect_file_type(&bytes);
                if file_type.kind() != FileKind::IMAGE {
                    return Err(KError::BadRequest("Intake media must be an image".into()));
                }
                let (width, height, duration) = self.analyze_file(&bytes, file_type)?;
                let relative_path = self.generate_file_path_at(
                    now,
                    &format!(
                        ".intake-{}.{}",
                        Uuid::new_v4().simple(),
                        file_type.extension()
                    ),
                );
                let file_size = self.write_new_file(&bytes, &relative_path)?;
                prepared.push(PreparedIntakeMedia {
                    index: *index,
                    hash: self.calculate_hash(&bytes),
                    file_type,
                    relative_path,
                    file_size,
                    width,
                    height,
                    duration,
                });
            }
            Ok(())
        })();
        if let Err(error) = prepare_result {
            for entry in &prepared {
                let _ = fs::remove_file(self.source_path(&entry.relative_path));
            }
            return Err(error);
        }

        let mut new_paths = Vec::new();
        let result = (|| -> Result<(), KError> {
            let mut db = self
                .db
                .get()
                .map_err(|e| KError::InternalServerError(format!("DB pool error: {e}")))?;
            let tx = crate::db::timing::immediate(&mut db).map_err(|e| {
                KError::InternalServerError(format!("Begin intake import transaction: {e}"))
            })?;
            let (owner, source_url, raw_media, raw_options, status, decision, version, raw_metadata):
                (i32, String, String, String, String, Option<String>, i64, String) = tx.query_row(
                "SELECT owner_user_id, source_url, media_json, import_options_json, status, review_decision, state_version, metadata_json FROM intakes WHERE id = ?1",
                [intake_id], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?, row.get(5)?, row.get(6)?, row.get(7)?))
            ).map_err(|_| KError::NotFound("Intake not found".into()))?;
            if status != "importing" || decision.as_deref() != Some("approved") {
                return Err(KError::Conflict(
                    "Intake is no longer approved for import".into(),
                ));
            }
            let mut media: Vec<IntakeMedia> = serde_json::from_str(&raw_media)?;
            let options: serde_json::Value = serde_json::from_str(&raw_options)?;
            let metadata: serde_json::Value = serde_json::from_str(&raw_metadata)?;
            let name = metadata
                .get("title")
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|title| !title.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("来源内容 #{intake_id}"));
            let group = options.get("group_mode").and_then(|value| value.as_str()) == Some("diff");
            let mut selected_tag_ids: Vec<i64> = options
                .get("selected_tag_ids")
                .and_then(serde_json::Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(serde_json::Value::as_i64)
                .collect();
            selected_tag_ids.sort_unstable();
            selected_tag_ids.dedup();
            let selected: Vec<usize> = media
                .iter()
                .filter(|entry| entry.selected == Some(true))
                .map(|entry| entry.media_index)
                .collect();
            prepared.sort_unstable_by_key(|entry| entry.index);
            let prepared_indexes: std::collections::BTreeSet<_> =
                prepared.iter().map(|entry| entry.index).collect();
            if selected.is_empty()
                || selected
                    .iter()
                    .copied()
                    .collect::<std::collections::BTreeSet<_>>()
                    != prepared_indexes
                || prepared_indexes.len() != prepared.len()
            {
                return Err(KError::Conflict("Intake media selection changed".into()));
            }

            let mut imported = std::collections::BTreeMap::new();
            let mut ids = Vec::with_capacity(prepared.len());
            let mut existing_covers = std::collections::BTreeSet::new();
            let mut next_sequence = None;
            for entry in &prepared {
                let selected_media = media
                    .get_mut(entry.index)
                    .ok_or_else(|| KError::Conflict("Intake media index changed".into()))?;
                if selected_media.content_hash.as_deref() != Some(entry.hash.as_str()) {
                    return Err(KError::Conflict("Staged media hash changed".into()));
                }
                let existing: Option<(i64, Option<i64>, Option<i64>, String)> = tx.query_row(
                    "SELECT id, deleted_at, diff_cover_id, COALESCE(source_url, '[]') FROM items WHERE hash = ?1",
                    [&entry.hash], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
                ).optional().map_err(|e| KError::InternalServerError(format!("Find duplicate Item failed: {e}")))?;
                let item_id = if let Some((id, deleted_at, diff_cover_id, sources)) = existing {
                    if deleted_at.is_some() {
                        return Err(KError::Conflict(format!("Item {id} is in the trash")));
                    }
                    if group {
                        if let Some(cover_id) = diff_cover_id {
                            existing_covers.insert(cover_id);
                        }
                    }
                    let mut urls: Vec<SourceUrl> = serde_json::from_str(&sources)?;
                    if !urls.iter().any(|url| url.url == source_url) {
                        urls.push(SourceUrl {
                            url: source_url.clone(),
                        });
                        tx.execute(
                            "UPDATE items SET source_url = ?1, updated_at = ?2 WHERE id = ?3",
                            params![serde_json::to_string(&urls)?, Utc::now().timestamp(), id],
                        )
                        .map_err(|e| {
                            KError::InternalServerError(format!("Update Item source failed: {e}"))
                        })?;
                    }
                    imported.entry(id).or_insert(ImportOutcome::Reused);
                    id
                } else {
                    let sequence = match next_sequence {
                        Some(sequence) => sequence,
                        None => self.next_file_sequence(&tx, now)?,
                    };
                    next_sequence = Some(sequence.checked_add(1).ok_or_else(|| {
                        KError::InternalServerError("File sequence exhausted".into())
                    })?);
                    let stem = Self::sequence_file_name(now, sequence);
                    let relative_path = self.generate_file_path_at(
                        now,
                        &format!("{stem}.{}", entry.file_type.extension()),
                    );
                    // Reserve this path exclusively before moving the prepared
                    // file over our own reservation.
                    let final_path = self.source_path(&relative_path);
                    fs::File::create_new(&final_path)?;
                    new_paths.push(relative_path.clone());
                    fs::rename(self.source_path(&entry.relative_path), final_path)?;
                    tx.execute(
                        "INSERT INTO items (name, created_at, updated_at, source_url, width, height, duration, file_type, file_path, file_size, creator, hash) VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                        params![name, now.timestamp(), serde_json::to_string(&vec![SourceUrl { url: source_url.clone() }])?,
                            (entry.width != 0).then_some(entry.width), (entry.height != 0).then_some(entry.height),
                            (entry.duration != 0).then_some(entry.duration), entry.file_type as i32,
                            relative_path.to_string_lossy(), entry.file_size, owner, entry.hash],
                    ).map_err(|e| KError::InternalServerError(format!("Insert intake Item failed: {e}")))?;
                    let id = tx.last_insert_rowid();
                    imported.insert(id, ImportOutcome::Created);
                    id
                };
                selected_media.item_id = Some(item_id);
                selected_media.status = "imported".into();
                ids.push(item_id);
            }
            if group {
                if existing_covers.len() > 1 {
                    return Err(KError::Conflict(
                        "所选图片属于多个已有差分组，请先合并差分组，或取消创建差分组后导入".into(),
                    ));
                }
                if let Some(&cover_id) = existing_covers.first() {
                    // Reuse the existing cover even when it is not selected in this Intake.
                    let cover = Self::get_item_by_id_tx(&tx, cover_id)?;
                    Self::ensure_image_item(&cover)?;
                    Self::validate_cover_item(&cover)?;
                    for item_id in &ids {
                        let item = Self::get_item_by_id_tx(&tx, *item_id)?;
                        Self::ensure_image_item(&item)?;
                        Self::append_group_member(&tx, cover_id, *item_id)?;
                    }
                } else {
                    let cover = ids[0];
                    let unique: std::collections::BTreeSet<_> = ids.iter().copied().collect();
                    if unique.len() < 2 {
                        return Err(KError::Conflict(
                            "Diff group requires two distinct Items".into(),
                        ));
                    }
                    Self::create_diff_group_tx(&tx, cover, &ids)?;
                }
            }
            let mut tag_changes = TagChanges::new(&self.events);
            if !selected_tag_ids.is_empty() {
                for tag_id in &selected_tag_ids {
                    let exists: bool = tx
                        .query_row(
                            "SELECT EXISTS(SELECT 1 FROM tags WHERE id = ?1 AND is_delete = 0)",
                            [tag_id],
                            |row| row.get(0),
                        )
                        .map_err(|e| {
                            KError::InternalServerError(format!("Validate intake tag failed: {e}"))
                        })?;
                    if !exists {
                        return Err(KError::Conflict(format!(
                            "Tag {tag_id} was deleted before the intake was imported"
                        )));
                    }
                }
                let mut related_item_ids = std::collections::BTreeSet::new();
                for item_id in &ids {
                    let cover_id: i64 = tx
                        .query_row(
                            "SELECT COALESCE(diff_cover_id, id) FROM items WHERE id = ?1 AND deleted_at IS NULL",
                            [item_id],
                            |row| row.get(0),
                        )
                        .map_err(|e| {
                            KError::InternalServerError(format!("Find intake Item group failed: {e}"))
                        })?;
                    related_item_ids.insert(cover_id);
                    let mut statement = tx
                        .prepare(
                            "SELECT id FROM items WHERE diff_cover_id = ?1 AND deleted_at IS NULL",
                        )
                        .map_err(|e| {
                            KError::InternalServerError(format!(
                                "Prepare intake group tags failed: {e}"
                            ))
                        })?;
                    let members = statement
                        .query_map([cover_id], |row| row.get::<_, i64>(0))
                        .map_err(|e| {
                            KError::InternalServerError(format!(
                                "Read intake group tags failed: {e}"
                            ))
                        })?
                        .collect::<Result<Vec<_>, _>>()
                        .map_err(|e| {
                            KError::InternalServerError(format!(
                                "Map intake group tags failed: {e}"
                            ))
                        })?;
                    related_item_ids.extend(members);
                }
                let now = Utc::now().timestamp();
                for item_id in related_item_ids {
                    for tag_id in &selected_tag_ids {
                        let changed = tx.execute(
                            "INSERT OR IGNORE INTO item_tags (item_id, tag_id, creator, created_at) VALUES (?1, ?2, ?3, ?4)",
                            params![item_id, tag_id, owner, now],
                        )
                        .map_err(|e| KError::InternalServerError(format!("Bind intake tag failed: {e}")))?;
                        tag_changes.record(item_id, changed > 0);
                    }
                }
            }
            let changed = tx.execute(
                "UPDATE intakes SET media_json = ?1, status = 'imported', error = NULL, next_retry_at = NULL, state_version = state_version + 1, updated_at = ?2 WHERE id = ?3 AND state_version = ?4 AND status = 'importing'",
                params![serde_json::to_string(&media)?, Utc::now().timestamp(), intake_id, version]
            ).map_err(|e| KError::InternalServerError(format!("Finish intake import failed: {e}")))?;
            if changed != 1 {
                return Err(KError::Conflict("Intake changed while importing".into()));
            }
            let operation = Uuid::new_v4();
            tag_changes.record_tx(&tx, &self.events, operation, owner)?;
            self.record_imports_tx(
                &tx,
                operation,
                owner,
                imported
                    .into_iter()
                    .map(|(item_id, outcome)| ImportedItem { item_id, outcome })
                    .collect(),
            )?;
            tx.commit().map_err(|e| {
                KError::InternalServerError(format!("Commit intake import failed: {e}"))
            })?;
            self.events.wake();
            Ok(())
        })();
        for entry in &prepared {
            let _ = fs::remove_file(self.source_path(&entry.relative_path));
        }
        if result.is_err() {
            for path in new_paths {
                let _ = fs::remove_file(self.source_path(&path));
            }
        }
        result
    }

    pub fn assign_diff_cover(&self, item_id: i64, diff_cover_id: i64) -> Result<(), KError> {
        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let tx = db
            .unchecked_transaction()
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {}", e)))?;

        Self::assign_diff_cover_tx(&tx, item_id, diff_cover_id)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {}", e)))?;
        Ok(())
    }

    pub(crate) fn assign_diff_cover_tx(
        tx: &rusqlite::Transaction<'_>,
        item_id: i64,
        diff_cover_id: i64,
    ) -> Result<(), KError> {
        let item = Self::get_item_by_id_tx(tx, item_id)?;
        Self::ensure_image_item(&item)?;
        if item.diff_cover_id.is_some() {
            return Err(KError::BadRequest(
                "Item already belongs to a diff group".into(),
            ));
        }

        let cover_item = Self::get_item_by_id_tx(tx, diff_cover_id)?;
        Self::ensure_image_item(&cover_item)?;
        Self::validate_cover_item(&cover_item)?;

        Self::append_group_member(tx, diff_cover_id, item_id)
    }

    pub fn remove_diff_cover(&self, item_id: i64) -> Result<(), KError> {
        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let tx = db
            .unchecked_transaction()
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {}", e)))?;

        let item = Self::get_item_by_id_tx(&tx, item_id)?;
        let Some(diff_cover_id) = item.diff_cover_id else {
            return Ok(());
        };

        if diff_cover_id != item.id {
            tx.execute(
                "UPDATE items SET diff_cover_id = NULL, diff_position = NULL WHERE id = ?1",
                params![item_id],
            )
            .map_err(|e| KError::InternalServerError(format!("Remove diff member error: {}", e)))?;

            if Self::select_group_replacement_item_id(&tx, diff_cover_id, -1)?.is_none() {
                Self::dissolve_diff_group(&tx, diff_cover_id)?;
            }
        } else if let Some(new_cover_item_id) =
            Self::select_group_replacement_item_id(&tx, diff_cover_id, item_id)?
        {
            Self::reassign_diff_group_cover(&tx, diff_cover_id, new_cover_item_id)?;
            tx.execute(
                "UPDATE items SET diff_cover_id = NULL, diff_position = NULL WHERE id = ?1",
                params![item_id],
            )
            .map_err(|e| KError::InternalServerError(format!("Remove diff cover error: {}", e)))?;
        } else {
            Self::dissolve_diff_group(&tx, diff_cover_id)?;
        }

        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {}", e)))?;
        Ok(())
    }

    pub fn change_diff_group_cover(
        &self,
        cover_item_id: i64,
        new_cover_item_id: i64,
    ) -> Result<(), KError> {
        if cover_item_id == new_cover_item_id {
            return Ok(());
        }

        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let tx = db
            .unchecked_transaction()
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {}", e)))?;

        let cover_item = Self::get_item_by_id_tx(&tx, cover_item_id)?;
        Self::validate_cover_item(&cover_item)?;

        let new_cover_item = Self::get_item_by_id_tx(&tx, new_cover_item_id)?;
        if new_cover_item.diff_cover_id != Some(cover_item_id) {
            return Err(KError::BadRequest(
                "new_cover_item_id must belong to the target diff group".into(),
            ));
        }

        Self::reassign_diff_group_cover(&tx, cover_item_id, new_cover_item_id)?;

        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {}", e)))?;
        Ok(())
    }

    pub fn dissolve_diff_group_by_item(&self, item_id: i64) -> Result<(), KError> {
        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let tx = db
            .unchecked_transaction()
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {}", e)))?;

        let item = Self::get_item_by_id_tx(&tx, item_id)?;
        let Some(diff_cover_id) = Self::resolve_diff_cover_id(&item) else {
            return Err(KError::BadRequest(
                "Item does not belong to a diff group".into(),
            ));
        };

        let cover_item = Self::get_item_by_id_tx(&tx, diff_cover_id)?;
        Self::validate_cover_item(&cover_item)?;
        Self::dissolve_diff_group(&tx, diff_cover_id)?;

        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {}", e)))?;
        Ok(())
    }

    #[cfg(test)]
    pub fn soft_delete_item(&self, item_id: i64, deleted_by: Option<i32>) -> Result<(), KError> {
        self.soft_delete_checked(item_id, deleted_by, None)
    }

    pub fn soft_delete_checked(
        &self,
        item_id: i64,
        deleted_by: Option<i32>,
        similarity_revision: Option<i64>,
    ) -> Result<(), KError> {
        let mut db = self.db.get().map_err(|e| e.to_string())?;
        let tx = db.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        if let Some(expected) = similarity_revision {
            super::similarity::check_targets(&tx, expected, &[item_id])?;
        }
        Self::soft_delete_item_tx(&tx, item_id, deleted_by)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        Ok(())
    }

    pub(crate) fn soft_delete_item_tx(
        tx: &rusqlite::Transaction<'_>,
        item_id: i64,
        deleted_by: Option<i32>,
    ) -> Result<(), KError> {
        let item = Self::get_item_by_id_tx(tx, item_id)?;

        if let Some(diff_cover_id) = item.diff_cover_id {
            if diff_cover_id == item.id {
                if let Some(new_cover_item_id) =
                    Self::select_group_replacement_item_id(tx, diff_cover_id, item_id)?
                {
                    Self::reassign_diff_group_cover(tx, diff_cover_id, new_cover_item_id)?;
                } else {
                    Self::dissolve_diff_group(tx, diff_cover_id)?;
                }
            } else {
                let replacement =
                    Self::select_group_replacement_item_id(tx, diff_cover_id, item_id)?;
                if replacement.is_none() {
                    Self::dissolve_diff_group(tx, diff_cover_id)?;
                }
            }
        }
        tx.execute(
            "UPDATE items SET deleted_at = ?1, deleted_by = ?2, diff_cover_id = NULL, diff_position = NULL, updated_at = ?1 WHERE id = ?3 AND deleted_at IS NULL",
            params![Utc::now().timestamp(), deleted_by, item_id],
        )
        .map_err(|e| KError::InternalServerError(format!("Soft delete item error: {}", e)))?;
        Ok(())
    }

    pub fn merge_images(
        &self,
        target_item_id: i64,
        item_ids: &[i64],
        actor: i32,
        similarity_revision: Option<i64>,
    ) -> Result<(), KError> {
        let ids: std::collections::BTreeSet<_> = item_ids.iter().copied().collect();
        if ids.len() < 2 || !ids.contains(&target_item_id) {
            return Err(KError::BadRequest(
                "请选择至少两张图片，并从中选择保留图片".into(),
            ));
        }
        let mut db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        let tx = db
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        if let Some(expected) = similarity_revision {
            super::similarity::check_targets(&tx, expected, item_ids)?;
        }
        Self::merge_images_tx(&tx, target_item_id, &ids, actor, &self.events)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(e.to_string()))?;
        self.events.wake();
        Ok(())
    }

    pub(super) fn merge_images_tx(
        tx: &rusqlite::Transaction<'_>,
        target_item_id: i64,
        ids: &std::collections::BTreeSet<i64>,
        actor: i32,
        events: &EventPublisher,
    ) -> Result<(), KError> {
        let target = Self::get_item_by_id_tx(tx, target_item_id)?;
        let mut selected = vec![target];
        for id in ids.iter().filter(|id| **id != target_item_id) {
            selected.push(Self::get_item_by_id_tx(tx, *id)?);
        }
        let mut seen_urls = std::collections::HashSet::new();
        let mut urls = Vec::new();
        for item in &selected {
            Self::ensure_image_item(item)?;
            for source in &item.source_url {
                let url = source.url.trim();
                if !url.is_empty() && seen_urls.insert(url.to_owned()) {
                    urls.push(SourceUrl {
                        url: url.to_owned(),
                    });
                }
            }
        }
        let json_ids = serde_json::to_string(ids)?;
        let tags: Vec<i64> = {
            let mut statement = tx.prepare("SELECT DISTINCT tag.id FROM item_tags relation JOIN tags tag ON tag.id = relation.tag_id AND tag.is_delete = 0 WHERE relation.item_id IN (SELECT value FROM json_each(?1))")
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            statement
                .query_map([&json_ids], |row| row.get(0))
                .map_err(|e| KError::InternalServerError(e.to_string()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| KError::InternalServerError(e.to_string()))?
        };
        for id in ids.iter().filter(|id| **id != target_item_id) {
            Self::soft_delete_item_tx(tx, *id, Some(actor))?;
        }
        let target = Self::get_item_by_id_tx(tx, target_item_id)?;
        let mut tag_targets = std::collections::BTreeSet::from([target_item_id]);
        if let Some(cover) = target.diff_cover_id {
            let mut statement = tx
                .prepare("SELECT id FROM items WHERE diff_cover_id = ?1 AND deleted_at IS NULL")
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            let members = statement
                .query_map([cover], |row| row.get::<_, i64>(0))
                .map_err(|e| KError::InternalServerError(e.to_string()))?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| KError::InternalServerError(e.to_string()))?;
            tag_targets.extend(members);
        }
        let mut changes = TagChanges::new(events);
        let now = Utc::now().timestamp();
        for id in tag_targets {
            for tag in &tags {
                let changed = tx.execute("INSERT OR IGNORE INTO item_tags (item_id, tag_id, creator, created_at) VALUES (?1, ?2, ?3, ?4)", params![id, tag, actor, now])
                    .map_err(|e| KError::InternalServerError(e.to_string()))?;
                changes.record(id, changed > 0);
            }
        }
        tx.execute(
            "UPDATE items SET source_url = ?1, updated_at = ?2 WHERE id = ?3",
            params![serde_json::to_string(&urls)?, now, target_item_id],
        )
        .map_err(|e| KError::InternalServerError(e.to_string()))?;
        changes.record_tx(tx, events, Uuid::new_v4(), actor)?;
        Ok(())
    }

    pub fn restore_item(&self, item_id: i64) -> Result<(), KError> {
        let now = Utc::now().timestamp();
        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let changed = db
            .execute(
                "UPDATE items SET deleted_at = NULL, deleted_by = NULL, updated_at = ?1 WHERE id = ?2 AND deleted_at IS NOT NULL",
                params![now, item_id],
            )
            .map_err(|e| KError::InternalServerError(format!("Restore item error: {}", e)))?;
        if changed != 1 {
            return Err(KError::BadRequest("Deleted item not found".into()));
        }
        Ok(())
    }

    pub fn list_deleted_items(&self) -> Result<Vec<DeletedItem>, KError> {
        common_select_all(
            self.db.clone(),
            "SELECT * FROM items WHERE deleted_at IS NOT NULL ORDER BY deleted_at DESC, id DESC",
            [],
            |row| {
                Ok(DeletedItem {
                    item: Item::from(row)?,
                    deleted_at: row.get(14)?,
                    deleted_by: row.get(15)?,
                })
            },
        )
    }

    pub fn purge_item(&self, item_id: i64) -> Result<(), KError> {
        let db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let tx = db
            .unchecked_transaction()
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {}", e)))?;
        let item = tx
            .query_row(
                "SELECT * FROM items WHERE id = ?1 AND deleted_at IS NOT NULL",
                params![item_id],
                Item::from,
            )
            .map_err(|_| KError::BadRequest("Deleted item not found".into()))?;

        tx.execute("DELETE FROM item_tags WHERE item_id = ?1", params![item_id])
            .map_err(|e| KError::InternalServerError(format!("Delete item tags error: {}", e)))?;
        let referenced: Vec<(i64, String)> = {
            let mut statement = tx.prepare(
                "SELECT id, media_json FROM intakes WHERE EXISTS (SELECT 1 FROM json_each(intakes.media_json) WHERE json_extract(value, '$.item_id') = ?1)"
            ).map_err(|e| KError::InternalServerError(format!("Find intake references error: {e}")))?;
            statement
                .query_map([item_id], |row| Ok((row.get(0)?, row.get(1)?)))
                .map_err(|e| {
                    KError::InternalServerError(format!("Read intake references error: {e}"))
                })?
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| {
                    KError::InternalServerError(format!("Collect intake references error: {e}"))
                })?
        };
        for (intake_id, raw_media) in referenced {
            let mut media: Vec<IntakeMedia> = serde_json::from_str(&raw_media)?;
            for entry in &mut media {
                if entry.item_id == Some(item_id) {
                    entry.item_id = None;
                }
            }
            tx.execute(
                "UPDATE intakes SET media_json = ?1, state_version = state_version + 1 WHERE id = ?2",
                params![serde_json::to_string(&media)?, intake_id],
            ).map_err(|e| KError::InternalServerError(format!("Clear intake references error: {e}")))?;
        }
        tx.execute("DELETE FROM items WHERE id = ?1", params![item_id])
            .map_err(|e| KError::InternalServerError(format!("Purge item error: {}", e)))?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {}", e)))?;

        self.remove_item_files(&item.file_path);
        Ok(())
    }

    fn remove_item_files(&self, file_path: &str) {
        let relative_path = Path::new(file_path);
        let source_path = self.source_path(relative_path);
        if let Err(err) = fs::remove_file(&source_path) {
            if err.kind() != io::ErrorKind::NotFound {
                log::warn!(
                    "remove item source file failed: {} ({})",
                    source_path.display(),
                    err
                );
            }
        }

        let snapshot_path = self.snapshot_path(relative_path);
        if let Err(err) = fs::remove_file(&snapshot_path) {
            if err.kind() != io::ErrorKind::NotFound {
                log::warn!(
                    "remove item snapshot file failed: {} ({})",
                    snapshot_path.display(),
                    err
                );
            }
        }

        let cover_path = self.cover_path(relative_path);
        if let Err(err) = fs::remove_file(&cover_path) {
            if err.kind() != io::ErrorKind::NotFound {
                log::warn!(
                    "remove item cover file failed: {} ({})",
                    cover_path.display(),
                    err
                );
            }
        }
    }

    pub fn get_item_detail_file(&self, item_id: i32) -> Result<PathBuf, KError> {
        let item = self.get_item_by_id(item_id as i64)?;
        Ok(self.detail_file_path(&item))
    }

    fn detail_file_path(&self, item: &Item) -> PathBuf {
        let relative_path = Path::new(&item.file_path);
        if Self::needs_cover(item.file_type) {
            let cover_path = self.cover_path(relative_path);
            if cover_path.exists() {
                return cover_path;
            }
        }
        self.source_path(relative_path)
    }

    pub fn get_deleted_item_preview_file(
        &self,
        item_id: i64,
        full: bool,
    ) -> Result<PathBuf, KError> {
        let db = self
            .db
            .get()
            .map_err(|error| KError::InternalServerError(error.to_string()))?;
        let item = db
            .query_row(
                "SELECT * FROM items WHERE id = ?1 AND deleted_at IS NOT NULL",
                [item_id],
                Item::from,
            )
            .optional()
            .map_err(|error| KError::InternalServerError(error.to_string()))?
            .ok_or_else(|| KError::NotFound("回收站中没有此项目".into()))?;
        let path = match item.file_type.kind() {
            FileKind::IMAGE if !full => self
                .existing_snapshot_path(&item)
                .unwrap_or_else(|| self.detail_file_path(&item)),
            FileKind::IMAGE | FileKind::VIDEO => self.detail_file_path(&item),
            FileKind::UNKNOWN => return Err(KError::NotFound("此文件类型不支持预览".into())),
        };
        Ok(path)
    }

    pub fn get_item_original_file(&self, item_id: i32) -> Result<PathBuf, KError> {
        let item = self.get_item_by_id(item_id as i64)?;
        let full_path = self.config.data_dir().join(Path::new(&item.file_path));
        if !full_path.exists() {
            return Err(KError::BadRequest(format!(
                "source file not found for item {}: {}",
                item_id,
                full_path.display()
            )));
        }

        Ok(full_path)
    }

    pub fn get_item_snapshot_file(&self, item_id: i32) -> Result<PathBuf, KError> {
        let item = self.get_item_by_id(item_id as i64)?;
        let file_type = item.file_type;
        match file_type.kind() {
            FileKind::IMAGE => {}
            FileKind::VIDEO => {
                return Err(KError::BadRequest(
                    "video snapshot is not supported yet".into(),
                ));
            }
            _ => return Err(KError::BadRequest("unsupported file type".into())),
        }

        // Reads never enqueue or generate derivatives. The source is the
        // degraded response while the periodic snapshot job catches up.
        Ok(self
            .existing_snapshot_path(&item)
            .unwrap_or_else(|| self.source_path(Path::new(&item.file_path))))
    }

    fn existing_snapshot_path(&self, item: &Item) -> Option<PathBuf> {
        let path = self.snapshot_path(Path::new(&item.file_path));
        path.is_file().then_some(path)
    }

    fn generate_snapshot_file(
        file_type: FileType,
        source_path: &Path,
        snapshot_path: &Path,
        origin_width: i32,
        origin_height: i32,
    ) -> Result<(), KError> {
        let (target_width, target_height) = Self::snapshot_target_size(origin_width, origin_height);
        let (rgb, src_width, src_height) = match file_type {
            _ => {
                let bytes = fs::read(source_path)
                    .map_err(|e| KError::BadGateway(format!("open image error: {}", e)))?;
                Self::decode_rgb_bytes(file_type, Some(source_path), &bytes)?
            }
        };
        let src = fir::Image::from_vec_u8(
            NonZeroU32::new(src_width).unwrap(),
            NonZeroU32::new(src_height).unwrap(),
            rgb,
            fir::PixelType::U8x3,
        )
        .map_err(|e| KError::BadRequest(format!("resize src image error: {}", e)))?;

        let mut dst = fir::Image::new(
            NonZeroU32::new(target_width).unwrap(),
            NonZeroU32::new(target_height).unwrap(),
            fir::PixelType::U8x3,
        );
        let mut resizer = fir::Resizer::new(fir::ResizeAlg::Convolution(fir::FilterType::Lanczos3));
        resizer
            .resize(&src.view(), &mut dst.view_mut())
            .map_err(|e| KError::BadGateway(format!("resize image error: {}", e)))?;

        if let Some(parent) = snapshot_path.parent() {
            fs::create_dir_all(parent)?;
        }

        let tmp_path = snapshot_path.with_extension(format!("png.{}.tmp", Uuid::new_v4()));
        let mut output = fs::File::create(&tmp_path)?;
        let rgb = dst.into_vec();
        let encoder = PngEncoder::new(&mut output);
        encoder
            .write_image(&rgb, target_width, target_height, ColorType::Rgb8.into())
            .map_err(|e| KError::BadGateway(format!("encode snapshot error: {}", e)))?;
        output.sync_all()?;
        fs::rename(&tmp_path, snapshot_path)?;

        Ok(())
    }

    // endregion: Query methods
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::intake_service::IntakeService;
    use crate::test_support::TestDatabase;
    use image::GenericImageView;

    fn service(database: &TestDatabase) -> ItemService {
        ItemService::new(database.pool.clone(), database.config())
    }

    #[test]
    fn daily_added_counts_use_insertion_time_and_only_active_images() {
        let db = TestDatabase::new();
        let first = db.insert_item("first", FileType::PNG);
        let second = db.insert_item("second", FileType::JPEG);
        let video = db.insert_item("video", FileType::MP4);
        let deleted = db.insert_item("deleted", FileType::PNG);
        let conn = db.pool.get().unwrap();
        let inserted: i64 = conn
            .query_row("SELECT added_at FROM items WHERE id=?1", [first], |row| {
                row.get(0)
            })
            .unwrap();
        assert!((Utc::now().timestamp() - inserted).abs() < 10);
        conn.execute(
            "UPDATE items SET created_at=1,added_at=100 WHERE id=?1",
            [first],
        )
        .unwrap();
        conn.execute("UPDATE items SET added_at=86500 WHERE id=?1", [second])
            .unwrap();
        conn.execute("UPDATE items SET added_at=100 WHERE id=?1", [video])
            .unwrap();
        conn.execute(
            "UPDATE items SET added_at=100,deleted_at=1 WHERE id=?1",
            [deleted],
        )
        .unwrap();
        drop(conn);
        let svc = service(&db);
        assert_eq!(
            svc.daily_added_counts(&[0, 86400, 172800]).unwrap(),
            vec![1, 1]
        );
        assert!(svc.daily_added_counts(&[0]).is_err());
        assert!(svc.daily_added_counts(&[i64::MIN, i64::MAX]).is_err());
    }

    fn png_bytes(width: u32, height: u32, color: [u8; 3]) -> Vec<u8> {
        let mut bytes = Vec::new();
        let pixels = std::iter::repeat_n(color, (width * height) as usize)
            .flatten()
            .collect::<Vec<_>>();
        PngEncoder::new(&mut bytes)
            .write_image(&pixels, width, height, ColorType::Rgb8.into())
            .unwrap();
        bytes
    }

    fn count_files(root: &Path) -> usize {
        if !root.exists() {
            return 0;
        }
        fs::read_dir(root)
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .map(|path| if path.is_dir() { count_files(&path) } else { 1 })
            .sum()
    }

    #[test]
    fn merge_images_unions_tags_and_links_then_soft_deletes_sources() {
        let database = TestDatabase::new();
        let service = service(&database);
        let target = database.insert_item("keep-name", FileType::PNG);
        let source = database.insert_item("source", FileType::JPEG);
        let other = database.insert_item("other", FileType::PNG);
        let first_tag = database.insert_tag("first-tag");
        let second_tag = database.insert_tag("second-tag");
        let deleted_tag = database.insert_tag("deleted-tag");
        database.bind_tag(target, first_tag);
        database.bind_tag(source, first_tag);
        database.bind_tag(source, second_tag);
        database.bind_tag(source, deleted_tag);
        let conn = database.pool.get().unwrap();
        conn.execute("UPDATE tags SET is_delete = 1 WHERE id = ?1", [deleted_tag])
            .unwrap();
        conn.execute(
            "UPDATE items SET source_url = ?1 WHERE id = ?2",
            params![
                r#"[{"url":"https://example.com/shared"},{"url":"https://example.com/keep"}]"#,
                target
            ],
        )
        .unwrap();
        conn.execute("UPDATE items SET source_url = ?1 WHERE id = ?2", params![r#"[{"url":" https://example.com/shared "},{"url":"https://example.com/source"},{"url":""}]"#, source]).unwrap();
        service
            .merge_images(target, &[source, target, source, other], 1, None)
            .unwrap();
        let kept = service.get_item_by_id(target).unwrap();
        assert_eq!(kept.name, "keep-name");
        assert_eq!(
            kept.source_url
                .iter()
                .map(|url| url.url.as_str())
                .collect::<Vec<_>>(),
            vec![
                "https://example.com/shared",
                "https://example.com/keep",
                "https://example.com/source"
            ]
        );
        assert_eq!(database.item_tag_ids(target), vec![first_tag, second_tag]);
        assert_eq!(
            database.item_tag_ids(source),
            vec![first_tag, second_tag, deleted_tag]
        );
        assert!(service.get_item_by_id(source).is_err());
        assert!(service.get_item_by_id(other).is_err());
        let actor: Option<i32> = conn
            .query_row(
                "SELECT deleted_by FROM items WHERE id = ?1",
                [source],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(actor, Some(1));
        service.restore_item(source).unwrap();
        assert_eq!(service.get_item_by_id(source).unwrap().name, "source");
    }

    #[test]
    fn merge_images_rolls_back_deletions_and_tags_if_final_write_fails() {
        let database = TestDatabase::new();
        let service = service(&database);
        let target = database.insert_item("target", FileType::PNG);
        let source = database.insert_item("source", FileType::PNG);
        let tag = database.insert_tag("source-tag");
        database.bind_tag(source, tag);
        service
            .create_diff_group(source, &[source, target])
            .unwrap();
        let conn = database.pool.get().unwrap();
        conn.execute_batch("CREATE TRIGGER fail_merge BEFORE UPDATE OF source_url ON items BEGIN SELECT RAISE(ABORT, 'test rollback'); END;").unwrap();
        assert!(
            service
                .merge_images(target, &[target, source], 1, None)
                .is_err()
        );
        assert!(service.get_item_by_id(source).is_ok());
        assert!(database.item_tag_ids(target).is_empty());
        assert_eq!(database.diff_cover_id(target), Some(source));
        assert_eq!(database.diff_cover_id(source), Some(source));
    }

    #[test]
    fn merge_images_only_deletes_selected_images_and_maintains_groups() {
        let database = TestDatabase::new();
        let service = service(&database);
        let ids: Vec<_> = (0..4)
            .map(|index| database.insert_item(&format!("merge-image-{index}"), FileType::PNG))
            .collect();
        service.create_diff_group(ids[0], &ids[..3]).unwrap();
        let tag = database.insert_tag("incoming-tag");
        database.bind_tag(ids[3], tag);
        service
            .merge_images(ids[1], &[ids[0], ids[1], ids[3]], 1, None)
            .unwrap();
        assert!(service.get_item_by_id(ids[0]).is_err());
        assert!(service.get_item_by_id(ids[3]).is_err());
        assert!(service.get_item_by_id(ids[2]).is_ok());
        assert_eq!(
            database.diff_cover_id(ids[1]),
            database.diff_cover_id(ids[2])
        );
        assert!(database.diff_cover_id(ids[1]).is_some());
        assert_eq!(database.item_tag_ids(ids[1]), vec![tag]);
        assert_eq!(database.item_tag_ids(ids[2]), vec![tag]);
    }

    #[test]
    fn merge_images_validates_all_targets_before_writing() {
        let database = TestDatabase::new();
        let service = service(&database);
        let target = database.insert_item("target", FileType::PNG);
        let source = database.insert_item("source", FileType::PNG);
        let video = database.insert_item("video", FileType::MP4);
        for (keep, ids) in [
            (target, vec![target, target]),
            (i64::MAX, vec![target, source]),
            (target, vec![target, source, i64::MAX]),
            (target, vec![target, source, video]),
        ] {
            assert!(service.merge_images(keep, &ids, 1, None).is_err());
            assert!(service.get_item_by_id(source).is_ok());
            assert!(
                service
                    .get_item_by_id(target)
                    .unwrap()
                    .source_url
                    .is_empty()
            );
        }
        service.soft_delete_item(source, Some(1)).unwrap();
        assert!(
            service
                .merge_images(target, &[target, source], 1, None)
                .is_err()
        );
        assert!(service.get_item_by_id(target).is_ok());
    }

    #[test]
    fn merge_diff_groups_expands_all_members_and_includes_ordinary_images() {
        let database = TestDatabase::new();
        let service = service(&database);
        let ids: Vec<_> = (0..6)
            .map(|index| database.insert_item(&format!("merge-{index}"), FileType::PNG))
            .collect();
        service.create_diff_group(ids[0], &ids[..3]).unwrap();
        service.create_diff_group(ids[3], &ids[3..5]).unwrap();
        service
            .merge_diff_groups(ids[3], &[ids[0], ids[3], ids[0]], &[ids[5], ids[5]])
            .unwrap();
        for id in &ids {
            assert_eq!(database.diff_cover_id(*id), Some(ids[3]));
        }
        assert_eq!(service.get_diff_group_items(ids[0]).unwrap().len(), 6);
        assert_eq!(
            service
                .get_diff_group_items(ids[3])
                .unwrap()
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>(),
            [ids[3], ids[4], ids[0], ids[1], ids[2], ids[5]]
        );
    }

    #[test]
    fn merge_diff_groups_rejects_changed_targets_without_partial_updates() {
        let database = TestDatabase::new();
        let service = service(&database);
        let ids: Vec<_> = (0..6)
            .map(|index| database.insert_item(&format!("merge-invalid-{index}"), FileType::PNG))
            .collect();
        service.create_diff_group(ids[0], &ids[..2]).unwrap();
        service.create_diff_group(ids[2], &ids[2..4]).unwrap();
        let video = database.insert_item("video", FileType::MP4);
        for (cover, groups, extras) in [
            (ids[4], vec![ids[0], ids[2]], vec![ids[4]]),
            (ids[0], vec![ids[0]], vec![ids[4]]),
            (ids[0], vec![ids[0], ids[3]], vec![ids[4]]),
            (ids[0], vec![ids[0], ids[2]], vec![ids[4], ids[1]]),
            (ids[0], vec![ids[0], ids[2]], vec![ids[4], i64::MAX]),
            (ids[0], vec![ids[0], ids[2]], vec![ids[4], video]),
        ] {
            assert!(service.merge_diff_groups(cover, &groups, &extras).is_err());
            assert_eq!(database.diff_cover_id(ids[0]), Some(ids[0]));
            assert_eq!(database.diff_cover_id(ids[1]), Some(ids[0]));
            assert_eq!(database.diff_cover_id(ids[2]), Some(ids[2]));
            assert_eq!(database.diff_cover_id(ids[3]), Some(ids[2]));
            assert_eq!(database.diff_cover_id(ids[4]), None);
        }
        service.change_diff_group_cover(ids[2], ids[3]).unwrap();
        assert!(matches!(
            service.merge_diff_groups(ids[0], &[ids[0], ids[2]], &[]),
            Err(KError::Conflict(_))
        ));
        assert_eq!(database.diff_cover_id(ids[3]), Some(ids[3]));
    }

    #[test]
    fn diff_group_can_change_cover_and_dissolve_from_a_member() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover = database.insert_item("cover", FileType::PNG);
        let member_a = database.insert_item("member-a", FileType::JPEG);
        let member_b = database.insert_item("member-b", FileType::WEBP);

        service
            .create_diff_group(cover, &[cover, member_a, member_b])
            .unwrap();
        assert_eq!(database.diff_cover_id(cover), Some(cover));
        assert_eq!(database.diff_cover_id(member_a), Some(cover));
        assert_eq!(database.diff_cover_id(member_b), Some(cover));

        service.change_diff_group_cover(cover, member_a).unwrap();
        assert_eq!(database.diff_cover_id(cover), Some(member_a));
        assert_eq!(database.diff_cover_id(member_a), Some(member_a));
        assert_eq!(database.diff_cover_id(member_b), Some(member_a));

        service.dissolve_diff_group_by_item(member_b).unwrap();
        assert_eq!(database.diff_cover_id(cover), None);
        assert_eq!(database.diff_cover_id(member_a), None);
        assert_eq!(database.diff_cover_id(member_b), None);
    }

    #[test]
    fn diff_group_detail_lists_the_cover_first() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover = database.insert_item("cover", FileType::PNG);
        let first_member = database.insert_item("first-member", FileType::JPEG);
        let second_member = database.insert_item("second-member", FileType::WEBP);

        service
            .create_diff_group(cover, &[cover, first_member, second_member])
            .unwrap();

        assert_eq!(
            service
                .get_diff_group_items(cover)
                .unwrap()
                .first()
                .map(|item| item.id),
            Some(cover)
        );
        assert_eq!(
            service
                .get_diff_group_items_raw(first_member)
                .unwrap()
                .first()
                .map(|item| item.id),
            Some(cover)
        );
    }

    #[test]
    fn removing_a_member_dissolves_a_two_item_group() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::JPEG);
        service.create_diff_group(cover, &[cover, member]).unwrap();

        service.remove_diff_cover(member).unwrap();

        assert_eq!(database.diff_cover_id(cover), None);
        assert_eq!(database.diff_cover_id(member), None);
    }

    #[test]
    fn removing_a_cover_reassigns_a_group_with_two_remaining_members() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover = database.insert_item("cover", FileType::PNG);
        let replacement = database.insert_item("replacement", FileType::JPEG);
        let member = database.insert_item("member", FileType::WEBP);
        service
            .create_diff_group(cover, &[cover, replacement, member])
            .unwrap();

        service.remove_diff_cover(cover).unwrap();

        assert_eq!(database.diff_cover_id(cover), None);
        assert_eq!(database.diff_cover_id(replacement), Some(replacement));
        assert_eq!(database.diff_cover_id(member), Some(replacement));
    }

    #[test]
    fn grouping_rejects_video_items_without_partial_updates() {
        let database = TestDatabase::new();
        let service = service(&database);
        let image = database.insert_item("image", FileType::PNG);
        let video = database.insert_item("video", FileType::MP4);

        let error = service
            .create_diff_group(image, &[image, video])
            .unwrap_err();

        assert!(matches!(error, KError::BadRequest(_)));
        assert_eq!(database.diff_cover_id(image), None);
        assert_eq!(database.diff_cover_id(video), None);
    }

    #[test]
    fn changing_cover_rejects_an_item_outside_the_group() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::JPEG);
        let outsider = database.insert_item("outsider", FileType::WEBP);
        service.create_diff_group(cover, &[cover, member]).unwrap();

        let error = service
            .change_diff_group_cover(cover, outsider)
            .unwrap_err();

        assert!(matches!(error, KError::BadRequest(_)));
        assert_eq!(database.diff_cover_id(cover), Some(cover));
        assert_eq!(database.diff_cover_id(member), Some(cover));
        assert_eq!(database.diff_cover_id(outsider), None);
    }

    #[test]
    fn diff_group_creation_rejects_invalid_sets_without_partial_updates() {
        let database = TestDatabase::new();
        let service = service(&database);
        let first = database.insert_item("first", FileType::PNG);
        let second = database.insert_item("second", FileType::JPEG);
        let third = database.insert_item("third", FileType::WEBP);

        assert!(matches!(
            service.create_diff_group(first, &[first, first]),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.create_diff_group(first, &[second, third]),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.create_diff_group(first, &[first, second, i64::MAX]),
            Err(KError::BadRequest(_))
        ));
        for id in [first, second, third] {
            assert_eq!(database.diff_cover_id(id), None);
        }

        service.create_diff_group(first, &[first, second]).unwrap();
        assert!(matches!(
            service.create_diff_group(second, &[second, third]),
            Err(KError::BadRequest(_))
        ));
        assert_eq!(database.diff_cover_id(first), Some(first));
        assert_eq!(database.diff_cover_id(second), Some(first));
        assert_eq!(database.diff_cover_id(third), None);
    }

    #[test]
    fn item_listing_hides_diff_members_and_applies_kind_and_tag_filters() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::JPEG);
        let standalone = database.insert_item("standalone", FileType::WEBP);
        let video = database.insert_item("video", FileType::MP4);
        let unknown = database.insert_item("unknown", FileType::UNKNOWN);
        let tag = database.insert_tag("tag");
        database.bind_tag(standalone, tag);
        service.create_diff_group(cover, &[cover, member]).unwrap();

        let all = service
            .get_items_paginated(1, 20, OrderByTime::Desc, None, None, None, None, None)
            .unwrap();
        let all_ids = all.into_iter().map(|item| item.id).collect::<Vec<_>>();
        assert!(all_ids.contains(&cover));
        assert!(!all_ids.contains(&member));
        assert!(all_ids.contains(&standalone));
        assert!(all_ids.contains(&video));
        assert!(all_ids.contains(&unknown));

        let images = service
            .get_items_paginated(
                1,
                20,
                OrderByTime::Desc,
                None,
                Some(FileKind::IMAGE),
                None,
                None,
                None,
            )
            .unwrap();
        assert_eq!(
            images
                .into_iter()
                .map(|item| item.id)
                .collect::<std::collections::HashSet<_>>(),
            [cover, standalone].into_iter().collect()
        );

        let unknowns = service
            .get_items_paginated(
                1,
                20,
                OrderByTime::Desc,
                None,
                Some(FileKind::UNKNOWN),
                None,
                None,
                None,
            )
            .unwrap();
        assert_eq!(unknowns.len(), 1);
        assert_eq!(unknowns[0].id, unknown);

        let tagged = service
            .get_items_paginated(
                1,
                20,
                OrderByTime::Desc,
                None,
                None,
                Some(vec![tag]),
                None,
                None,
            )
            .unwrap();
        assert_eq!(tagged.len(), 1);
        assert_eq!(tagged[0].id, standalone);
    }

    #[test]
    fn item_listing_uses_or_for_tags_and_applies_inclusive_time_bounds() {
        let database = TestDatabase::new();
        let service = service(&database);
        let first = database.insert_item("first", FileType::PNG);
        let second = database.insert_item("second", FileType::JPEG);
        let outside = database.insert_item("outside", FileType::WEBP);
        let first_tag = database.insert_tag("first-tag");
        let second_tag = database.insert_tag("second-tag");
        database.bind_tag(first, first_tag);
        database.bind_tag(second, second_tag);
        let conn = database.pool.get().unwrap();
        conn.execute(
            "UPDATE items SET created_at = CASE id WHEN ?1 THEN 100 WHEN ?2 THEN 200 ELSE 300 END",
            params![first, second],
        )
        .unwrap();
        drop(conn);

        let filtered = service
            .get_items_paginated(
                1,
                20,
                OrderByTime::Asc,
                None,
                None,
                Some(vec![first_tag, second_tag]),
                Some(100),
                Some(200),
            )
            .unwrap();
        assert_eq!(
            filtered.iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![first, second]
        );
        assert!(!filtered.iter().any(|item| item.id == outside));
    }

    #[test]
    fn soft_deleting_a_cover_reassigns_the_group_and_preserves_its_tag_relations() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover = database.insert_item("cover", FileType::PNG);
        let replacement = database.insert_item("replacement", FileType::JPEG);
        let member = database.insert_item("member", FileType::WEBP);
        let tag = database.insert_tag("tag");
        database.bind_tag(cover, tag);
        service
            .create_diff_group(cover, &[cover, replacement, member])
            .unwrap();

        service.soft_delete_item(cover, None).unwrap();

        assert!(matches!(
            service.get_item_by_id(cover),
            Err(KError::BadRequest(_))
        ));
        assert_eq!(database.diff_cover_id(replacement), Some(replacement));
        assert_eq!(database.diff_cover_id(member), Some(replacement));
        assert_eq!(database.item_tag_ids(cover), vec![tag]);
    }

    #[test]
    fn soft_deleting_an_imported_item_keeps_its_intake_history_and_can_be_restored() {
        let database = TestDatabase::new();
        let service = service(&database);
        let intake_service = IntakeService::new(database.pool.clone());
        let item_id = database.insert_item("imported", FileType::PNG);
        let tag_id = database.insert_tag("imported-tag");
        database.bind_tag(item_id, tag_id);
        let intake_id = {
            let conn = database.pool.get().unwrap();
            let mut media = IntakeMedia::queued(0, "https://i.pximg.net/a.png".into());
            media.status = "imported".into();
            media.selected = Some(true);
            media.item_id = Some(item_id);
            conn.execute("INSERT INTO intakes (owner_user_id, provider, source_key, source_url, media_count, media_json, review_decision, status, created_at, updated_at) VALUES (1, 'pixiv', '1', 'https://www.pixiv.net/artworks/1', 1, ?1, 'approved', 'imported', 1, 1)",
                [serde_json::to_string(&vec![media]).unwrap()]).unwrap();
            conn.last_insert_rowid()
        };

        service.soft_delete_item(item_id, Some(7)).unwrap();

        let intake = intake_service.get(1, intake_id).unwrap();
        assert_eq!(intake.status, "imported");
        assert_eq!(intake.media[0].item_id, Some(item_id));
        let deleted = service.list_deleted_items().unwrap();
        assert_eq!(deleted.len(), 1);
        assert_eq!(deleted[0].item.id, item_id);
        assert_eq!(deleted[0].deleted_by, Some(7));

        service.restore_item(item_id).unwrap();
        assert_eq!(service.get_item_by_id(item_id).unwrap().id, item_id);
        assert_eq!(database.item_tag_ids(item_id), vec![tag_id]);
        assert!(service.list_deleted_items().unwrap().is_empty());

        service.soft_delete_item(item_id, Some(7)).unwrap();
        service.purge_item(item_id).unwrap();
        let intake = intake_service.get(1, intake_id).unwrap();
        assert_eq!(intake.media[0].item_id, None);
        assert!(database.item_tag_ids(item_id).is_empty());
    }

    fn approved_intake(
        database: &TestDatabase,
        item_service: &ItemService,
        bytes: &[Vec<u8>],
        group: bool,
    ) -> (i64, Vec<(usize, PathBuf)>) {
        let conn = database.pool.get().unwrap();
        let now = Utc::now().timestamp();
        conn.execute(
            "INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, review_decision, created_at, updated_at) VALUES (1, 'pixiv', ?1, ?2, 'importing', 'approved', ?3, ?3)",
            params![Uuid::new_v4().to_string(), "https://www.pixiv.net/artworks/42", now],
        ).unwrap();
        let id = conn.last_insert_rowid();
        let mut media = Vec::new();
        let mut paths = Vec::new();
        for (index, content) in bytes.iter().enumerate() {
            let relative = format!("intake-staging/{id}/{index}/original");
            let path = database.config().cache_dir().join(&relative);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, content).unwrap();
            let mut entry = IntakeMedia::queued(index, format!("https://i.pximg.net/{index}.png"));
            entry.status = "staged".into();
            entry.selected = Some(true);
            entry.staging_path = Some(relative);
            entry.content_hash = Some(item_service.calculate_hash(content));
            entry.file_size = Some(content.len() as i64);
            media.push(entry);
            paths.push((index, path));
        }
        conn.execute(
            "UPDATE intakes SET media_count = ?1, media_json = ?2, import_options_json = ?3 WHERE id = ?4",
            params![media.len() as i64, serde_json::to_string(&media).unwrap(),
                serde_json::json!({"selected_media_indexes": (0..media.len()).collect::<Vec<_>>(),
                    "group_mode": if group { "diff" } else { "none" }}).to_string(), id],
        ).unwrap();
        (id, paths)
    }

    #[test]
    fn intake_files_share_the_daily_sequence_with_uploads_and_keep_titles() {
        let database = TestDatabase::new();
        let service = service(&database);
        let now = Local::now();
        let date = now.format("%Y-%m-%d");
        let timestamp = now.timestamp();
        let uploaded = png_bytes(2, 2, [1, 2, 3]);
        let upload_id = service
            .insert_with_source_url_return_id_at(&uploaded, 1, None, None, timestamp, timestamp)
            .unwrap();
        let upload = service.get_item_by_id(upload_id).unwrap();
        assert_eq!(upload.name, format!("{date} 001"));

        let missing_id = service
            .insert_with_source_url_return_id_at(
                &png_bytes(2, 2, [9, 8, 7]),
                1,
                Some(&format!("{date} 004")),
                None,
                timestamp,
                timestamp,
            )
            .unwrap();
        let missing = service.get_item_original_file(missing_id as i32).unwrap();
        service.soft_delete_item(missing_id, None).unwrap();
        fs::remove_file(missing).unwrap();

        let first = png_bytes(2, 2, [4, 5, 6]);
        let second = png_bytes(2, 2, [7, 8, 9]);
        let (id, paths) = approved_intake(
            &database,
            &service,
            &[first.clone(), uploaded.clone(), second.clone()],
            false,
        );
        database
            .pool
            .get()
            .unwrap()
            .execute(
                "UPDATE intakes SET metadata_json = ?1 WHERE id = ?2",
                params![r#"{"title":"作品标题"}"#, id],
            )
            .unwrap();
        service.import_approved_intake(id, &paths).unwrap();

        let intake = IntakeService::new(database.pool.clone())
            .get(1, id)
            .unwrap();
        for (index, suffix, expected) in [(0, "005", first), (2, "006", second)] {
            let item = service
                .get_item_by_id(intake.media[index].item_id.unwrap())
                .unwrap();
            assert_eq!(item.name, "作品标题");
            let relative_path = service.generate_file_path_at(now, &format!("{date} {suffix}.png"));
            assert_eq!(Path::new(&item.file_path), relative_path);
            assert_eq!(
                fs::read(service.source_path(&relative_path)).unwrap(),
                expected
            );
        }
        assert_eq!(intake.media[1].item_id, Some(upload_id));
        assert_eq!(
            service.get_item_by_id(upload_id).unwrap().file_path,
            upload.file_path
        );
        assert_eq!(count_files(&database.config().data_dir()), 3);

        let unindexed =
            service.source_path(&service.generate_file_path_at(now, &format!("{date} 007.jpg")));
        fs::write(&unindexed, b"unindexed file").unwrap();
        let next = service
            .insert_with_source_url_return_id_at(
                &png_bytes(2, 2, [2, 3, 4]),
                1,
                None,
                None,
                timestamp,
                timestamp,
            )
            .unwrap();
        assert_eq!(
            service.get_item_by_id(next).unwrap().name,
            format!("{date} 008")
        );
        assert_eq!(fs::read(unindexed).unwrap(), b"unindexed file");
    }

    #[test]
    fn intake_events_share_operation_and_are_not_published_on_final_transaction_failure() {
        use crate::events::{EventKind, EventSystem};
        use std::sync::mpsc;
        use std::time::Duration;
        let database = TestDatabase::new();
        let mut system = EventSystem::new(crate::common::env::EventConfig {
            delay_ms: 20,
            ..Default::default()
        });
        let (sender, receiver) = mpsc::channel();
        for (name, kind) in [
            ("intake_tags", EventKind::ItemTagsChanged),
            ("intake_items", EventKind::ItemsImported),
        ] {
            let sender = sender.clone();
            system
                .register(name, kind, move |event| {
                    sender
                        .send((
                            event.operation_id,
                            event.actor_id,
                            event.occurred_at,
                            event.payload.clone(),
                        ))
                        .unwrap();
                    crate::events::HookResult::Succeeded
                })
                .unwrap();
        }
        let jobs = crate::service::job_service::JobService::new(database.pool.clone());
        let publisher = system.build(jobs.clone()).unwrap();
        let service = service(&database).with_events(publisher.clone());
        let tag = database.insert_tag("event-tag");
        let (id, paths) = approved_intake(
            &database,
            &service,
            &[png_bytes(2, 2, [4, 5, 6]), png_bytes(2, 2, [6, 5, 4])],
            true,
        );
        let conn = database.pool.get().unwrap();
        conn.execute(
            "UPDATE intakes SET import_options_json=?1 WHERE id=?2",
            params![
                serde_json::json!({"group_mode":"diff","selected_tag_ids":[tag]}).to_string(),
                id
            ],
        )
        .unwrap();
        conn.execute_batch("CREATE TRIGGER reject_intake_finish BEFORE UPDATE OF status ON intakes WHEN NEW.status='imported' BEGIN SELECT RAISE(ABORT, 'test rejection'); END;").unwrap();
        assert!(service.import_approved_intake(id, &paths).is_err());
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM internal_events", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        let count: i64 = conn
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 0);
        conn.execute_batch("DROP TRIGGER reject_intake_finish;")
            .unwrap();
        conn.execute_batch("CREATE TRIGGER reject_event_record BEFORE INSERT ON internal_events BEGIN SELECT RAISE(ABORT, 'test event failure'); END;").unwrap();
        assert!(service.import_approved_intake(id, &paths).is_err());
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM internal_events", [], |r| r
                .get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(
            conn.query_row("SELECT COUNT(*) FROM items", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            0
        );
        conn.execute_batch("DROP TRIGGER reject_event_record")
            .unwrap();
        service.import_approved_intake(id, &paths).unwrap();
        drop(conn);
        crate::events::tests::run_due(&database, &publisher, &jobs);
        let mut operation = None;
        let mut tag_ids = std::collections::BTreeSet::new();
        let mut imported_ids = std::collections::BTreeSet::new();
        for _ in 0..2 {
            let (id, actor, at, event) = receiver.recv_timeout(Duration::from_secs(3)).unwrap();
            assert_eq!(*operation.get_or_insert(id), id);
            assert_eq!(actor, 1);
            assert!(at > 0);
            match event {
                EventPayload::ItemTagsChanged(ids) => {
                    tag_ids.extend(ids);
                }
                EventPayload::ItemsImported(items) => {
                    assert!(items.iter().all(|i| i.outcome == ImportOutcome::Created));
                    imported_ids.extend(items.into_iter().map(|i| i.item_id));
                }
                _ => panic!("unexpected channel event"),
            }
        }
        assert_eq!(tag_ids.len(), 2);
        assert_eq!(tag_ids, imported_ids);
        for id in tag_ids {
            assert_eq!(database.item_tag_ids(id), vec![tag]);
        }
    }

    #[test]
    fn approved_intake_imports_all_selected_media_in_one_diff_group() {
        let database = TestDatabase::new();
        let service = service(&database);
        let first = png_bytes(2, 2, [255, 0, 0]);
        let second = png_bytes(2, 2, [0, 0, 255]);
        let (id, paths) = approved_intake(&database, &service, &[first, second], true);
        service.import_approved_intake(id, &paths).unwrap();
        let record = IntakeService::new(database.pool.clone())
            .get(1, id)
            .unwrap();
        assert_eq!(record.status, "imported");
        let ids: Vec<i64> = record
            .media
            .iter()
            .map(|entry| entry.item_id.unwrap())
            .collect();
        assert_eq!(database.diff_cover_id(ids[0]), Some(ids[0]));
        assert_eq!(database.diff_cover_id(ids[1]), Some(ids[0]));
        assert_ne!(ids[0], ids[1]);
        for item_id in ids {
            assert_eq!(
                service.get_item_by_id(item_id).unwrap().name,
                format!("来源内容 #{id}")
            );
        }
    }

    #[test]
    fn intake_positions_follow_selected_pages_and_append_only_new_members() {
        let db = TestDatabase::new();
        let service = service(&db);
        let intakes = IntakeService::new(db.pool.clone());
        let bytes: Vec<_> = (0..6).map(|i| png_bytes(2, 2, [i, 0, 0])).collect();
        // Store a later page as an older ordinary Item before creating the group.
        let (single, paths) = approved_intake(&db, &service, &bytes[2..3], false);
        service.import_approved_intake(single, &paths).unwrap();
        let existing = intakes.get(1, single).unwrap().media[0].item_id.unwrap();
        let (first, mut paths) = approved_intake(&db, &service, &bytes[..4], true);
        db.pool.get().unwrap().execute("UPDATE intakes SET media_json=json_set(media_json,'$[0].selected',json('false')) WHERE id=?1",[first]).unwrap();
        paths.remove(0);
        paths.reverse();
        service.import_approved_intake(first, &paths).unwrap();
        let pages = intakes.get(1, first).unwrap().media;
        let cover = pages[1].item_id.unwrap();
        let third = pages[3].item_id.unwrap();
        let order = || {
            service
                .get_diff_group_items(cover)
                .unwrap()
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(), [cover, existing, third]);
        service
            .reorder_diff_group(cover, &order(), &[cover, third, existing])
            .unwrap();
        let (append, mut paths) = approved_intake(
            &db,
            &service,
            &[
                bytes[5].clone(),
                bytes[2].clone(),
                bytes[4].clone(),
                bytes[5].clone(),
            ],
            true,
        );
        paths.reverse();
        service.import_approved_intake(append, &paths).unwrap();
        let appended = intakes.get(1, append).unwrap().media;
        assert_eq!(
            order(),
            [
                cover,
                third,
                existing,
                appended[0].item_id.unwrap(),
                appended[2].item_id.unwrap()
            ]
        );
    }

    #[test]
    fn group_reorder_checks_snapshot_and_keeps_relative_order_across_cover_changes() {
        let db = TestDatabase::new();
        let service = service(&db);
        let ids: Vec<_> = (0..4)
            .map(|i| db.insert_item(&i.to_string(), FileType::PNG))
            .collect();
        let (a, b, c, d) = (ids[0], ids[1], ids[2], ids[3]);
        service.create_diff_group(a, &ids).unwrap();
        let reordered = [a, d, b, c];
        service.reorder_diff_group(a, &ids, &reordered).unwrap();
        assert!(matches!(
            service.reorder_diff_group(a, &ids, &ids),
            Err(KError::Conflict(_))
        ));
        for invalid in [
            vec![b, a, d, c],
            vec![a, d, c],
            vec![a, b, b, c],
            vec![a, d, b, 9999],
        ] {
            assert!(matches!(
                service.reorder_diff_group(a, &reordered, &invalid),
                Err(KError::BadRequest(_))
            ));
        }
        let order = |id| {
            service
                .get_diff_group_items_raw(id)
                .unwrap()
                .into_iter()
                .map(|item| item.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(order(d), reordered);
        service.change_diff_group_cover(a, c).unwrap();
        assert_eq!(order(a), [c, a, d, b]);
        service.remove_diff_cover(c).unwrap();
        assert_eq!(order(d), [a, d, b]);
    }

    #[test]
    fn approved_intake_applies_selected_tags_to_every_imported_diff_member() {
        let database = TestDatabase::new();
        let service = service(&database);
        let tag_id = database.insert_tag("from-intake");
        let first = png_bytes(2, 2, [255, 0, 0]);
        let second = png_bytes(2, 2, [0, 0, 255]);
        let (id, paths) = approved_intake(&database, &service, &[first, second], true);
        database
            .pool
            .get()
            .unwrap()
            .execute(
                "UPDATE intakes SET import_options_json = ?1 WHERE id = ?2",
                params![
                    serde_json::json!({"group_mode":"diff", "selected_tag_ids":[tag_id]})
                        .to_string(),
                    id
                ],
            )
            .unwrap();

        service.import_approved_intake(id, &paths).unwrap();
        let record = IntakeService::new(database.pool.clone())
            .get(1, id)
            .unwrap();
        for media in record.media {
            assert_eq!(database.item_tag_ids(media.item_id.unwrap()), vec![tag_id]);
        }
    }

    #[test]
    fn approved_intake_reuses_existing_cover_and_preserves_unselected_members() {
        let database = TestDatabase::new();
        let service = service(&database);
        let cover_bytes = png_bytes(2, 2, [255, 0, 0]);
        let member_bytes = png_bytes(2, 2, [0, 255, 0]);
        let new_bytes = png_bytes(2, 2, [0, 0, 255]);
        let (first_id, first_paths) = approved_intake(
            &database,
            &service,
            &[cover_bytes.clone(), member_bytes.clone()],
            true,
        );
        service
            .import_approved_intake(first_id, &first_paths)
            .unwrap();
        let intakes = IntakeService::new(database.pool.clone());
        let first = intakes.get(1, first_id).unwrap();
        let cover = first.media[0].item_id.unwrap();
        let member = first.media[1].item_id.unwrap();
        let tag = database.insert_tag("review-tag");
        // The first selected image is new; the original cover is not selected.
        let (id, paths) = approved_intake(
            &database,
            &service,
            &[new_bytes, member_bytes.clone()],
            true,
        );
        database
            .pool
            .get()
            .unwrap()
            .execute(
                "UPDATE intakes SET import_options_json = ?1 WHERE id = ?2",
                params![
                    serde_json::json!({"group_mode":"diff", "selected_tag_ids":[tag]}).to_string(),
                    id
                ],
            )
            .unwrap();
        service.import_approved_intake(id, &paths).unwrap();
        let imported = intakes.get(1, id).unwrap();
        assert_eq!(imported.status, "imported");
        assert_eq!(imported.media[1].item_id, Some(member));
        let added = imported.media[0].item_id.unwrap();
        for item in [cover, member, added] {
            assert_eq!(database.diff_cover_id(item), Some(cover));
            assert_eq!(database.item_tag_ids(item), vec![tag]);
        }
        // Repeated imports and reversed page order do not change the cover.
        for bytes in [
            vec![member_bytes.clone(), cover_bytes],
            vec![member_bytes.clone(), member_bytes],
        ] {
            let (id, paths) = approved_intake(&database, &service, &bytes, true);
            service.import_approved_intake(id, &paths).unwrap();
            assert_eq!(intakes.get(1, id).unwrap().status, "imported");
            assert_eq!(database.diff_cover_id(member), Some(cover));
            assert_eq!(database.diff_cover_id(cover), Some(cover));
        }
        assert_eq!(count_files(&database.config().data_dir()), 3);
    }

    #[test]
    fn approved_intake_rejects_multiple_existing_groups_atomically() {
        let database = TestDatabase::new();
        let service = service(&database);
        let bytes: Vec<_> = (1..=5)
            .map(|value| png_bytes(2, 2, [value, 0, 0]))
            .collect();
        let intakes = IntakeService::new(database.pool.clone());
        let mut covers = Vec::new();
        for pair in bytes[..4].chunks(2) {
            let (id, paths) = approved_intake(&database, &service, pair, true);
            service.import_approved_intake(id, &paths).unwrap();
            covers.push(intakes.get(1, id).unwrap().media[0].item_id.unwrap());
        }
        let (id, paths) = approved_intake(
            &database,
            &service,
            &[bytes[4].clone(), bytes[1].clone(), bytes[3].clone()],
            true,
        );
        assert!(matches!(
            service.import_approved_intake(id, &paths),
            Err(KError::Conflict(_))
        ));
        assert_eq!(count_files(&database.config().data_dir()), 4);
        assert_eq!(
            database
                .pool
                .get()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM items", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            4
        );
        for cover in covers {
            assert_eq!(database.diff_cover_id(cover), Some(cover));
        }
        let failed = intakes.get(1, id).unwrap();
        assert!(failed.media.iter().all(|media| media.item_id.is_none()));
    }

    #[test]
    fn duplicate_hash_diff_conflict_rolls_back_items_and_new_files() {
        let database = TestDatabase::new();
        let service = service(&database);
        let bytes = png_bytes(2, 2, [255, 0, 0]);
        let (id, paths) = approved_intake(&database, &service, &[bytes.clone(), bytes], true);
        assert!(matches!(
            service.import_approved_intake(id, &paths),
            Err(KError::Conflict(_))
        ));
        assert_eq!(
            database
                .pool
                .get()
                .unwrap()
                .query_row("SELECT COUNT(*) FROM items", [], |row| row.get::<_, i64>(0))
                .unwrap(),
            0
        );
        assert_eq!(count_files(&database.config().data_dir()), 0);
        assert_eq!(
            IntakeService::new(database.pool.clone())
                .get(1, id)
                .unwrap()
                .status,
            "importing"
        );
    }

    #[test]
    fn soft_delete_preserves_files_and_purge_removes_them() {
        let database = TestDatabase::new();
        let service = service(&database);
        let id = service
            .insert_with_source_url_return_id_at(
                &png_bytes(400, 400, [5, 10, 15]),
                1,
                Some("delete-files"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();
        service.generate_item_derivatives(id as i32).unwrap();
        let item = service.get_item_by_id(id).unwrap();
        let relative_path = Path::new(&item.file_path);
        let source = service.source_path(relative_path);
        let snapshot = service.snapshot_path(relative_path);
        let cover = service.cover_path(relative_path);
        fs::create_dir_all(cover.parent().unwrap()).unwrap();
        fs::write(&cover, b"cover").unwrap();
        assert!(source.exists());
        assert!(snapshot.exists());
        assert!(cover.exists());

        service.soft_delete_item(id, None).unwrap();

        assert!(source.exists());
        assert!(snapshot.exists());
        assert!(cover.exists());
        assert!(matches!(
            service.get_item_by_id(id),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.get_item_detail_file(id as i32),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.get_item_original_file(id as i32),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.get_item_snapshot_file(id as i32),
            Err(KError::BadRequest(_))
        ));

        service.purge_item(id).unwrap();
        assert!(!source.exists());
        assert!(!snapshot.exists());
        assert!(!cover.exists());
    }

    #[test]
    fn reimporting_a_soft_deleted_hash_restores_the_existing_item() {
        let database = TestDatabase::new();
        let service = service(&database);
        let bytes = png_bytes(12, 8, [3, 6, 9]);
        let item_id = service
            .insert_from_bytes_with_source_url(
                &bytes,
                1,
                vec![SourceUrl {
                    url: "https://example.test/original".into(),
                }],
            )
            .unwrap();
        service.soft_delete_item(item_id, None).unwrap();

        let restored_id = service
            .insert_from_bytes_with_source_url(
                &bytes,
                1,
                vec![SourceUrl {
                    url: "https://example.test/reimport".into(),
                }],
            )
            .unwrap();

        assert_eq!(restored_id, item_id);
        assert_eq!(service.list_item_ids().unwrap(), vec![item_id as i32]);
        assert!(service.list_deleted_items().unwrap().is_empty());
        assert_eq!(
            service
                .insert_from_bytes_with_source_url(
                    &bytes,
                    1,
                    vec![SourceUrl {
                        url: "https://example.test/reimport".into(),
                    }],
                )
                .unwrap(),
            item_id
        );
        assert_eq!(
            service
                .get_item_by_id(item_id)
                .unwrap()
                .source_url
                .into_iter()
                .map(|source| source.url)
                .collect::<Vec<_>>(),
            vec![
                "https://example.test/original".to_string(),
                "https://example.test/reimport".to_string(),
            ]
        );
    }

    #[test]
    fn image_ingest_persists_metadata_source_url_and_original_file() {
        let database = TestDatabase::new();
        let service = service(&database);
        let bytes = png_bytes(12, 8, [20, 40, 60]);
        let urls = vec![SourceUrl {
            url: "https://example.com/image.png".into(),
        }];

        let id = service
            .insert_with_source_url_return_id_at(
                &bytes,
                5,
                Some("fixture"),
                Some(&urls),
                1_700_000_000,
                1_700_000_100,
            )
            .unwrap();

        let item = service.get_item_by_id(id).unwrap();
        assert_eq!(item.name, "fixture");
        assert_eq!(item.width, Some(12));
        assert_eq!(item.height, Some(8));
        assert_eq!(item.file_type, FileType::PNG);
        assert_eq!(item.creator, 5);
        assert_eq!(item.source_url[0].url, "https://example.com/image.png");
        let original = service.get_item_original_file(id as i32).unwrap();
        assert_eq!(fs::read(&original).unwrap(), bytes);
        assert_eq!(service.get_item_detail_file(id as i32).unwrap(), original);
    }

    #[test]
    fn duplicate_hash_reuses_the_existing_item_without_writing_an_orphan_file() {
        let database = TestDatabase::new();
        let service = service(&database);
        let bytes = png_bytes(4, 4, [1, 2, 3]);
        let first_id = service
            .insert_with_source_url_return_id_at(
                &bytes,
                1,
                Some("first"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();

        let duplicate_id = service
            .insert_with_source_url_return_id_at(
                &bytes,
                1,
                Some("duplicate"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();

        assert_eq!(duplicate_id, first_id);
        assert_eq!(service.list_item_ids().unwrap().len(), 1);
        assert_eq!(count_files(&database.config().data_dir()), 1);
    }

    #[test]
    fn malformed_recognized_image_failure_does_not_leave_an_orphan_file() {
        let database = TestDatabase::new();
        let service = service(&database);
        let malformed_png = b"\x89PNG\r\n\x1a\ntruncated";

        assert!(
            service
                .insert_with_source_url_return_id_at(
                    malformed_png,
                    1,
                    Some("broken"),
                    None,
                    1_700_000_000,
                    1_700_000_000,
                )
                .is_err()
        );
        assert!(service.list_item_ids().unwrap().is_empty());
        assert_eq!(count_files(&database.config().data_dir()), 0);
    }

    #[test]
    fn derivatives_generate_and_cache_a_scaled_snapshot_for_large_images() {
        let database = TestDatabase::new();
        let service = service(&database);
        let bytes = png_bytes(400, 400, [80, 100, 120]);
        let id = service
            .insert_with_source_url_return_id_at(
                &bytes,
                1,
                Some("large"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();
        let original = service.get_item_original_file(id as i32).unwrap();

        service.generate_item_derivatives(id as i32).unwrap();
        let snapshot = service.get_item_snapshot_file(id as i32).unwrap();

        assert_ne!(snapshot, original);
        assert!(snapshot.exists());
        assert_eq!(image::open(&snapshot).unwrap().dimensions(), (360, 360));
        assert_eq!(service.get_item_snapshot_file(id as i32).unwrap(), snapshot);
    }

    #[test]
    fn small_images_use_the_original_as_the_snapshot() {
        let database = TestDatabase::new();
        let service = service(&database);
        let bytes = png_bytes(20, 20, [200, 100, 50]);
        let id = service
            .insert_with_source_url_return_id_at(
                &bytes,
                1,
                Some("small"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();

        let original = service.get_item_original_file(id as i32).unwrap();
        service.generate_item_derivatives(id as i32).unwrap();

        assert_eq!(service.get_item_snapshot_file(id as i32).unwrap(), original);
        assert_eq!(count_files(&database.config().cache_dir()), 0);
    }

    #[test]
    fn snapshot_candidates_exclude_small_images() {
        let database = TestDatabase::new();
        let service = service(&database);
        let small = service
            .insert_with_source_url_return_id_at(
                &png_bytes(20, 20, [1, 2, 3]),
                1,
                Some("small-queue"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();
        let large = service
            .insert_with_source_url_return_id_at(
                &png_bytes(400, 400, [4, 5, 6]),
                1,
                Some("large-queue"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();

        let large_path = service.get_item_by_id(large).unwrap().file_path;
        assert_eq!(
            service.list_snapshot_candidates(0, 10).unwrap(),
            vec![(large as i32, large_path)]
        );
        assert_ne!(small, large);
    }

    #[test]
    fn manual_snapshot_refresh_scope_applies_id_and_time_filters() {
        let database = TestDatabase::new();
        let service = service(&database);
        let first = service
            .insert_with_source_url_return_id_at(
                &png_bytes(400, 400, [1, 2, 3]),
                1,
                Some("first-refresh"),
                None,
                100,
                100,
            )
            .unwrap();
        let second = service
            .insert_with_source_url_return_id_at(
                &png_bytes(400, 400, [4, 5, 6]),
                1,
                Some("second-refresh"),
                None,
                200,
                200,
            )
            .unwrap();
        let third = service
            .insert_with_source_url_return_id_at(
                &png_bytes(400, 400, [7, 8, 9]),
                1,
                Some("third-refresh"),
                None,
                300,
                300,
            )
            .unwrap();

        let scope = service
            .create_snapshot_refresh_scope(Some(first), Some(third), Some(150), Some(250))
            .unwrap();
        assert_eq!(scope.upper_item_id, second);
        assert_eq!(
            service.count_snapshot_refresh_candidates(&scope).unwrap(),
            1
        );
        assert_eq!(
            service
                .list_snapshot_refresh_candidates(&scope, 0, 10)
                .unwrap(),
            vec![second]
        );
    }

    #[test]
    fn manual_thumbnail_refresh_overwrites_an_existing_snapshot() {
        let database = TestDatabase::new();
        let service = service(&database);
        let id = service
            .insert_with_source_url_return_id_at(
                &png_bytes(400, 400, [255, 0, 0]),
                1,
                Some("force-refresh"),
                None,
                100,
                100,
            )
            .unwrap();
        service.generate_item_derivatives(id as i32).unwrap();
        let item = service.get_item_by_id(id).unwrap();
        let snapshot_path = service.snapshot_path(Path::new(&item.file_path));
        let source_path = service.source_path(Path::new(&item.file_path));
        fs::write(&source_path, png_bytes(400, 400, [0, 255, 0])).unwrap();

        service.refresh_item_derivatives(id).unwrap();

        let pixel = ImageReader::open(snapshot_path)
            .unwrap()
            .decode()
            .unwrap()
            .to_rgb8()
            .get_pixel(0, 0)
            .0;
        assert_eq!(pixel, [0, 255, 0]);
    }

    #[test]
    fn snapshot_lookup_rejects_video_and_unknown_file_types() {
        let database = TestDatabase::new();
        let service = service(&database);
        let video = database.insert_item("video", FileType::MP4);
        let unknown = database.insert_item("unknown", FileType::UNKNOWN);

        let video_error = service.get_item_snapshot_file(video as i32).unwrap_err();
        assert!(matches!(video_error, KError::BadRequest(message) if message.contains("video")));
        let unknown_error = service.get_item_snapshot_file(unknown as i32).unwrap_err();
        assert!(
            matches!(unknown_error, KError::BadRequest(message) if message.contains("unsupported"))
        );
    }

    #[test]
    fn original_lookup_reports_a_missing_source_file() {
        let database = TestDatabase::new();
        let service = service(&database);
        let id = service
            .insert_with_source_url_return_id_at(
                &png_bytes(2, 2, [1, 1, 1]),
                1,
                Some("missing-source"),
                None,
                1_700_000_000,
                1_700_000_000,
            )
            .unwrap();
        let original = service.get_item_original_file(id as i32).unwrap();
        fs::remove_file(original).unwrap();

        assert!(matches!(
            service.get_item_original_file(id as i32),
            Err(KError::BadRequest(message)) if message.contains("source file not found")
        ));
    }

    #[test]
    fn unsupported_files_are_reimported_in_resumable_batches() {
        let database = TestDatabase::new();
        let service = service(&database);
        let scan_root = database.config().data_dir().join("2025/02/03");
        fs::create_dir_all(&scan_root).unwrap();
        let supported = scan_root.join("a.bin");
        let unknown = scan_root.join("b.bin");
        fs::write(&supported, png_bytes(3, 2, [9, 8, 7])).unwrap();
        fs::write(&unknown, b"unknown").unwrap();

        let (first, next, total, complete) = service
            .reimport_unsupported_files_batch(2025, Some(2), Some(3), 4, 0, 1, || false, || false)
            .unwrap();
        assert_eq!(first.scanned, 1);
        assert_eq!(first.reimported, 1, "{:?}", first.errors);
        assert_eq!((next, total, complete), (0, 2, false));
        assert!(!supported.exists());
        assert!(unknown.exists());

        let (second, next, total, complete) = service
            .reimport_unsupported_files_batch(
                2025,
                Some(2),
                Some(3),
                4,
                next,
                1,
                || false,
                || false,
            )
            .unwrap();
        assert_eq!(second.scanned, 1);
        assert_eq!(second.reimported, 0);
        assert_eq!((next, total, complete), (1, 1, true));
        let items = service
            .get_items_paginated(1, 10, OrderByTime::Asc, None, None, None, None, None)
            .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].name, "a");
        assert_eq!(items[0].creator, 4);
    }
}

// endregion: ItemService implementation

#[derive(Debug, Clone)]
pub enum OrderByTime {
    Asc,
    Desc,
}
