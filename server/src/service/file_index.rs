use crate::common::response::KError;
use crate::db::DbPool;
use chrono::{Datelike, NaiveDate};
use rusqlite::params;
use serde::{Deserialize, Serialize};
use std::{fs, io, path::Path};

pub const JOB_KIND: &str = "scan_file_index";
const SAMPLE_LIMIT: usize = 20;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct FileIndexRange {
    pub start_date: String,
    pub end_date: String,
}

impl FileIndexRange {
    pub fn validated(&self) -> Result<(NaiveDate, usize), KError> {
        let parse_date = |value: &str| {
            NaiveDate::parse_from_str(value, "%Y-%m-%d")
                .ok()
                .filter(|date| (1..=9999).contains(&date.year()) && date.to_string() == value)
                .ok_or_else(|| KError::BadRequest("日期必须为有效的 YYYY-MM-DD".into()))
        };
        let start = parse_date(&self.start_date)?;
        let end = parse_date(&self.end_date)?;
        let span = (end - start).num_days();
        if !(0..366).contains(&span) {
            return Err(KError::BadRequest(
                "起始日期不能晚于结束日期，范围最多 366 天".into(),
            ));
        }
        Ok((start, span as usize + 1))
    }
}

#[derive(Default, Deserialize, Serialize)]
pub struct FileIndexReport {
    pub files_checked: usize,
    pub indexed_paths_checked: usize,
    pub unreferenced_count: usize,
    pub missing_count: usize,
    pub unreferenced_samples: Vec<String>,
    pub missing_samples: Vec<String>,
}

impl FileIndexReport {
    pub fn scan_day(&mut self, db: &DbPool, data_dir: &Path, day: NaiveDate) -> Result<(), KError> {
        let partition = day.format("%Y/%m/%d").to_string();
        let directory_exists = is_date_directory(data_dir, &partition)?;
        let conn = db.get().map_err(db_error)?;
        let prefix = format!("{partition}/");
        if directory_exists {
            let mut check = conn
                .prepare("SELECT EXISTS(SELECT 1 FROM items WHERE file_path = ?1)")
                .map_err(db_error)?;
            for entry in fs::read_dir(data_dir.join(&partition))? {
                let entry = entry?;
                if !entry.file_type()?.is_file() {
                    continue;
                }
                self.files_checked += 1;
                // SQLite only stores UTF-8 paths. An unrepresentable file
                // name cannot have an exact matching item path.
                let name = entry.file_name();
                let referenced = match name.to_str() {
                    Some(name) => check
                        .query_row([format!("{prefix}{name}")], |row| row.get::<_, bool>(0))
                        .map_err(db_error)?,
                    None => false,
                };
                if !referenced {
                    self.unreferenced_count += 1;
                    if self.unreferenced_samples.len() < SAMPLE_LIMIT {
                        self.unreferenced_samples
                            .push(format!("{prefix}{}", name.to_string_lossy()));
                    }
                }
            }
        }

        // '/' sorts immediately before '0' in the path index. This range
        // covers exactly this partition, including paths from the trash.
        let mut indexed = conn
            .prepare("SELECT DISTINCT file_path FROM items WHERE file_path >= ?1 AND file_path < ?2 ORDER BY file_path")
            .map_err(db_error)?;
        let mut rows = indexed
            .query(params![prefix, format!("{partition}0")])
            .map_err(db_error)?;
        while let Some(row) = rows.next().map_err(db_error)? {
            let path: String = row.get(0).map_err(db_error)?;
            self.indexed_paths_checked += 1;
            let name = &path[prefix.len()..];
            let is_regular_file = if directory_exists
                && !name.is_empty()
                && !name.contains('/')
                && name != "."
                && name != ".."
            {
                match fs::symlink_metadata(data_dir.join(&path)) {
                    Ok(metadata) => metadata.is_file(),
                    Err(error) if error.kind() == io::ErrorKind::NotFound => false,
                    Err(error) => return Err(error.into()),
                }
            } else {
                false
            };
            if !is_regular_file {
                self.missing_count += 1;
                if self.missing_samples.len() < SAMPLE_LIMIT {
                    self.missing_samples.push(path);
                }
            }
        }
        Ok(())
    }
}

fn is_date_directory(data_dir: &Path, partition: &str) -> io::Result<bool> {
    let mut directory = data_dir.to_path_buf();
    for part in partition.split('/') {
        directory.push(part);
        match fs::symlink_metadata(&directory) {
            Ok(metadata) if metadata.is_dir() => (),
            Ok(_) => return Err(io::Error::other("日期目录不是普通目录")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        }
    }
    Ok(true)
}

fn db_error(error: impl std::fmt::Display) -> KError {
    KError::InternalServerError(error.to_string())
}
