use crate::common::response::KError;
use crate::service::item_service::{ItemService, SourceUrl};
use crate::service::item_tag_service::ItemTagService;
use crate::service::tag_service::{TagService, TagUpsert};
use serde::Deserialize;
use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Deserialize)]
struct RootMetadata {
    #[serde(default)]
    folders: Vec<Folder>,
    #[serde(default, rename = "tagsGroups")]
    tags_groups: Vec<TagGroup>,
}

#[derive(Deserialize)]
struct Folder {
    #[serde(default)]
    id: String,
    name: String,
    #[serde(default)]
    children: Vec<Folder>,
}

#[derive(Deserialize)]
struct TagGroup {
    name: String,
    #[serde(default)]
    tags: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct ImportStats {
    created: usize,
    existing: usize,
    reactivated: usize,
    input_duplicates: usize,
    skipped_empty: usize,
    folder_nodes: usize,
    tag_groups: usize,
}

pub fn import_eagle_tags(
    tag_service: &TagService,
    body: &[u8],
    creator: i32,
) -> Result<ImportStats, KError> {
    let raw = String::from_utf8(body.to_vec())
        .map_err(|_| KError::BadRequest("Invalid UTF-8 metadata file".into()))?;
    let metadata: RootMetadata = serde_json::from_str(&raw)?;

    let mut stats = ImportStats::default();
    let mut cache: HashMap<String, i64> = HashMap::new();

    fn ensure_tag(
        name: &str,
        parent_id: Option<i64>,
        tag_service: &TagService,
        creator: i32,
        stats: &mut ImportStats,
        cache: &mut HashMap<String, i64>,
    ) -> Result<i64, KError> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            stats.skipped_empty += 1;
            return Err(KError::BadRequest("Tag name is required".into()));
        }

        if let Some(&id) = cache.get(trimmed) {
            stats.input_duplicates += 1;
            return Ok(id);
        }

        let (id, state) = tag_service.ensure_tag_by_name(trimmed, parent_id, creator)?;
        match state {
            TagUpsert::Created => stats.created += 1,
            TagUpsert::Existing => stats.existing += 1,
            TagUpsert::Reactivated => stats.reactivated += 1,
        }
        cache.insert(trimmed.to_string(), id);
        Ok(id)
    }

    for group in &metadata.tags_groups {
        let group_name = group.name.trim();
        if group_name.is_empty() {
            stats.skipped_empty += 1;
            continue;
        }
        let parent_id = ensure_tag(
            group_name,
            None,
            tag_service,
            creator,
            &mut stats,
            &mut cache,
        )?;
        stats.tag_groups += 1;

        for tag in &group.tags {
            let tag_name = tag.trim();
            if tag_name.is_empty() {
                stats.skipped_empty += 1;
                continue;
            }
            let _ = ensure_tag(
                tag_name,
                Some(parent_id),
                tag_service,
                creator,
                &mut stats,
                &mut cache,
            )?;
        }
    }

    let mut stack: Vec<(&Folder, Option<i64>)> =
        metadata.folders.iter().map(|f| (f, None)).collect();
    while let Some((folder, parent_id)) = stack.pop() {
        let name = folder.name.trim();
        let mut current_parent = parent_id;
        if !name.is_empty() {
            let id = ensure_tag(
                name,
                parent_id,
                tag_service,
                creator,
                &mut stats,
                &mut cache,
            )?;
            current_parent = Some(id);
            stats.folder_nodes += 1;
        } else {
            stats.skipped_empty += 1;
        }

        for child in &folder.children {
            stack.push((child, current_parent));
        }
    }

    Ok(stats)
}

#[derive(Default, Serialize)]
pub struct EagleCheckStats {
    pub items_total: usize,
    pub items_skipped_deleted: usize,
    pub items_missing_metadata: usize,
    pub items_missing_file: usize,
    pub tag_total: usize,
    pub folder_nodes: usize,
    pub tag_groups: usize,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize)]
pub struct EagleImportStats {
    pub items_imported: usize,
    pub item_failed: usize,
    pub items_skipped_deleted: usize,
    pub items_missing_metadata: usize,
    pub items_missing_file: usize,
    pub tag_missing: usize,
    pub tag_bind_failed: usize,
    pub tag_import: ImportStats,
    pub errors: Vec<String>,
}

impl EagleImportStats {
    pub fn merge_batches(previous: Option<Self>, current: Self) -> Self {
        let Some(mut previous) = previous else {
            return current;
        };

        previous.items_imported += current.items_imported;
        previous.item_failed += current.item_failed;
        previous.items_skipped_deleted += current.items_skipped_deleted;
        previous.items_missing_metadata += current.items_missing_metadata;
        previous.items_missing_file += current.items_missing_file;
        previous.tag_missing += current.tag_missing;
        previous.tag_bind_failed += current.tag_bind_failed;
        previous.errors.extend(current.errors);
        previous
    }
}

#[derive(Deserialize)]
struct ItemMetadata {
    name: String,
    ext: String,
    #[serde(default)]
    tags: Vec<String>,
    #[serde(default)]
    folders: Vec<String>,
    #[serde(default, rename = "isDeleted")]
    is_deleted: bool,
    #[serde(default)]
    url: String,
    #[serde(default, rename = "btime")]
    btime: u64,
    #[serde(default, rename = "mtime")]
    mtime: u64,
}

fn load_root_metadata(root_dir: &Path) -> Result<(RootMetadata, Vec<u8>), KError> {
    let metadata_path = root_dir.join("metadata.json");
    let raw = fs::read(&metadata_path)
        .map_err(|error| eagle_library_io_error(&metadata_path, "metadata.json", error))?;
    let parsed: RootMetadata = serde_json::from_slice(&raw)?;
    Ok((parsed, raw))
}

fn eagle_library_io_error(path: &Path, target: &str, error: std::io::Error) -> KError {
    let message = match error.kind() {
        std::io::ErrorKind::NotFound => {
            format!("Eagle library {target} not found: {}", path.display())
        }
        std::io::ErrorKind::PermissionDenied => {
            format!("Eagle library {target} is not readable: {}", path.display())
        }
        _ => format!(
            "failed to access Eagle library {target} at {}: {error}",
            path.display()
        ),
    };
    KError::BadRequest(message)
}

/// Validate the fixed Eagle library structure without enumerating its images.
pub fn validate_eagle_library(root_dir: &Path) -> Result<(), KError> {
    let root = fs::metadata(root_dir)
        .map_err(|error| eagle_library_io_error(root_dir, "root directory", error))?;
    if !root.is_dir() {
        return Err(KError::BadRequest(format!(
            "Eagle library root is not a directory: {}",
            root_dir.display()
        )));
    }

    let _ = load_root_metadata(root_dir)?;
    let images_dir = root_dir.join("images");
    fs::read_dir(&images_dir)
        .map_err(|error| eagle_library_io_error(&images_dir, "images directory", error))?;
    Ok(())
}

fn collect_folder_map(folders: &[Folder], map: &mut HashMap<String, String>, count: &mut usize) {
    for folder in folders {
        if !folder.id.is_empty() {
            map.insert(folder.id.clone(), folder.name.clone());
        }
        if !folder.name.trim().is_empty() {
            *count += 1;
        }
        collect_folder_map(&folder.children, map, count);
    }
}

fn read_item_metadata(path: &Path) -> Result<ItemMetadata, KError> {
    let raw =
        fs::read(path).map_err(|_| KError::BadRequest("item metadata.json not found".into()))?;
    Ok(serde_json::from_slice(&raw)?)
}

fn for_each_item_dir(
    images_dir: &Path,
    prefix: Option<&str>,
    mut f: impl FnMut(PathBuf) -> Result<(), KError>,
) -> Result<(), KError> {
    let entries = fs::read_dir(images_dir)
        .map_err(|error| eagle_library_io_error(images_dir, "images directory", error))?;
    for entry in entries {
        let entry = entry.map_err(|_| KError::BadRequest("read images dir failed".into()))?;
        let file_type = entry
            .file_type()
            .map_err(|_| KError::BadRequest("read images dir failed".into()))?;
        if !file_type.is_dir() {
            continue;
        }
        let name = entry.file_name();
        if let Some(prefix) = prefix {
            if let Some(name) = name.to_str() {
                if !name.starts_with(prefix) {
                    continue;
                }
            }
        }
        f(entry.path())?;
    }
    Ok(())
}

struct ItemDirWithMeta {
    dir: PathBuf,
    meta: Option<ItemMetadata>,
    btime: u64,
}

fn collect_item_dirs_with_meta(
    images_dir: &Path,
    prefix: Option<&str>,
) -> Result<Vec<ItemDirWithMeta>, KError> {
    let mut result = Vec::new();
    for_each_item_dir(images_dir, prefix, |dir| {
        let meta_path = dir.join("metadata.json");
        let meta = read_item_metadata(&meta_path).ok();
        let btime = meta.as_ref().map(|m| m.btime).unwrap_or(u64::MAX);
        result.push(ItemDirWithMeta { dir, meta, btime });
        Ok(())
    })?;
    Ok(result)
}

pub fn check_eagle_import(
    root_dir: &Path,
    folder_prefix: Option<&str>,
    skip_tag_import: bool,
) -> Result<EagleCheckStats, KError> {
    let (metadata, _) = load_root_metadata(root_dir)?;
    let images_dir = root_dir.join("images");

    let mut stats = EagleCheckStats::default();

    if !skip_tag_import {
        let mut tag_set: HashSet<String> = HashSet::new();
        for group in &metadata.tags_groups {
            let group_name = group.name.trim();
            if !group_name.is_empty() {
                tag_set.insert(group_name.to_string());
                stats.tag_groups += 1;
            }
            for tag in &group.tags {
                let tag_name = tag.trim();
                if !tag_name.is_empty() {
                    tag_set.insert(tag_name.to_string());
                }
            }
        }

        let mut folder_count = 0usize;
        let mut folder_map = HashMap::new();
        collect_folder_map(&metadata.folders, &mut folder_map, &mut folder_count);
        stats.folder_nodes = folder_count;
        for name in folder_map.values() {
            let trimmed = name.trim();
            if !trimmed.is_empty() {
                tag_set.insert(trimmed.to_string());
            }
        }
        stats.tag_total = tag_set.len();
    }

    for_each_item_dir(&images_dir, folder_prefix, |dir| {
        stats.items_total += 1;
        let metadata_path = dir.join("metadata.json");
        let item_metadata = match read_item_metadata(&metadata_path) {
            Ok(metadata) => metadata,
            Err(_) => {
                stats.items_missing_metadata += 1;
                return Ok(());
            }
        };
        if item_metadata.is_deleted {
            stats.items_skipped_deleted += 1;
            return Ok(());
        }
        let file_path = dir.join(format!("{}.{}", item_metadata.name, item_metadata.ext));
        if !file_path.exists() {
            stats.items_missing_file += 1;
        }
        Ok(())
    })?;

    Ok(stats)
}

pub fn import_eagle_batch(
    root_dir: &Path,
    folder_prefix: Option<&str>,
    skip_tag_import: bool,
    tag_service: &TagService,
    item_service: &ItemService,
    item_tag_service: &ItemTagService,
    creator: i32,
    start_index: usize,
    batch_size: usize,
    should_abort: impl Fn() -> bool,
    should_yield: impl Fn() -> bool,
    mut progress: Option<&mut dyn FnMut(usize, usize)>,
) -> Result<(EagleImportStats, usize, usize, bool), KError> {
    let abort_error = || KError::BadRequest("Task aborted".into());

    let (metadata, raw) = load_root_metadata(root_dir)?;
    let images_dir = root_dir.join("images");
    let mut item_dirs = collect_item_dirs_with_meta(&images_dir, folder_prefix)?;

    if should_abort() {
        return Err(abort_error());
    }

    let tag_import = if skip_tag_import {
        ImportStats::default()
    } else {
        import_eagle_tags(tag_service, &raw, creator)?
    };

    let mut folder_map = HashMap::new();
    let mut folder_count = 0usize;
    collect_folder_map(&metadata.folders, &mut folder_map, &mut folder_count);

    let mut stats = EagleImportStats::default();
    stats.tag_import = tag_import;

    let mut tag_id_cache: HashMap<String, Option<i64>> = HashMap::new();

    item_dirs.sort_by(|a, b| a.btime.cmp(&b.btime));
    let total = item_dirs.len();
    if let Some(cb) = progress.as_mut() {
        cb(0, total);
    }

    let mut processed = 0usize;
    let end_index = start_index.saturating_add(batch_size);
    for (index, entry) in item_dirs.into_iter().enumerate() {
        if index < start_index {
            continue;
        }
        if index >= end_index {
            break;
        }
        if should_yield() {
            break;
        }
        if should_abort() {
            return Err(abort_error());
        }

        let meta_path = entry.dir.join("metadata.json");
        if entry.meta.is_none() && !meta_path.exists() {
            stats.items_missing_metadata += 1;
            processed += 1;
            if let Some(cb) = progress.as_mut() {
                cb(processed, total);
            }
            continue;
        }
        let item_meta = match entry.meta.or_else(|| read_item_metadata(&meta_path).ok()) {
            Some(meta) => meta,
            None => {
                stats.items_missing_metadata += 1;
                stats
                    .errors
                    .push(format!("{}: failed to read metadata", entry.dir.display()));
                processed += 1;
                if let Some(cb) = progress.as_mut() {
                    cb(processed, total);
                }
                continue;
            }
        };
        if item_meta.is_deleted {
            stats.items_skipped_deleted += 1;
            processed += 1;
            if let Some(cb) = progress.as_mut() {
                cb(processed, total);
            }
            continue;
        }

        let file_name = format!("{}.{}", item_meta.name, item_meta.ext);
        let file_path = entry.dir.join(file_name);
        if !file_path.exists() {
            stats.items_missing_file += 1;
            processed += 1;
            if let Some(cb) = progress.as_mut() {
                cb(processed, total);
            }
            continue;
        }

        let bytes = match fs::read(&file_path) {
            Ok(b) => b,
            Err(_) => {
                stats.items_missing_file += 1;
                stats
                    .errors
                    .push(format!("{}: failed to read item file", file_path.display()));
                processed += 1;
                if let Some(cb) = progress.as_mut() {
                    cb(processed, total);
                }
                continue;
            }
        };
        let source_url = if item_meta.url.trim().is_empty() {
            None
        } else {
            Some(vec![SourceUrl {
                url: item_meta.url.trim().to_string(),
            }])
        };

        if should_abort() {
            return Err(abort_error());
        }

        let created_at_ts = (item_meta.btime / 1000) as i64;
        let updated_at_ts = if item_meta.mtime > 0 {
            (item_meta.mtime / 1000) as i64
        } else {
            created_at_ts
        };
        let item_id = match item_service.insert_with_source_url_return_id_at(
            &bytes,
            creator,
            None,
            source_url.as_ref(),
            created_at_ts,
            updated_at_ts,
        ) {
            Ok(id) => id,
            Err(err) => {
                stats.item_failed += 1;
                stats
                    .errors
                    .push(format!("{}: {:?}", file_path.display(), err));
                processed += 1;
                if let Some(cb) = progress.as_mut() {
                    cb(processed, total);
                }
                continue;
            }
        };
        stats.items_imported += 1;

        let mut tag_names: HashSet<String> = HashSet::new();
        for tag in item_meta.tags {
            let trimmed = tag.trim();
            if !trimmed.is_empty() {
                tag_names.insert(trimmed.to_string());
            }
        }
        for folder_id in item_meta.folders {
            if let Some(name) = folder_map.get(&folder_id) {
                let trimmed = name.trim();
                if !trimmed.is_empty() {
                    tag_names.insert(trimmed.to_string());
                }
            }
        }

        for tag_name in tag_names {
            if should_abort() {
                return Err(abort_error());
            }

            let tag_id = if let Some(cached) = tag_id_cache.get(&tag_name) {
                *cached
            } else {
                let found = tag_service.get_tag_id_by_name(&tag_name)?;
                tag_id_cache.insert(tag_name.clone(), found);
                found
            };

            if let Some(tag_id) = tag_id {
                if let Err(err) = item_tag_service.bind_tag(item_id, tag_id, creator) {
                    stats.tag_bind_failed += 1;
                    stats.errors.push(format!(
                        "{}: bind tag '{}' failed: {:?}",
                        file_path.display(),
                        tag_name,
                        err
                    ));
                }
            } else if !skip_tag_import {
                stats.tag_missing += 1;
                stats.errors.push(format!(
                    "{}: tag '{}' missing",
                    file_path.display(),
                    tag_name
                ));
            }
        }

        processed += 1;
        if let Some(cb) = progress.as_mut() {
            cb(processed, total);
        }
    }

    let next_index = total.min(start_index.saturating_add(processed));
    Ok((stats, next_index, total, next_index >= total))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::service::item_service::ItemService;
    use crate::service::item_tag_service::ItemTagService;
    use crate::service::tag_service::TagService;
    use crate::test_support::TestDatabase;
    use image::codecs::png::PngEncoder;
    use image::{ColorType, ImageEncoder};
    use serde_json::json;

    fn png_bytes(color: [u8; 3]) -> Vec<u8> {
        let mut bytes = Vec::new();
        PngEncoder::new(&mut bytes)
            .write_image(&color, 1, 1, ColorType::Rgb8.into())
            .unwrap();
        bytes
    }

    fn write_fixture(root: &Path) {
        fs::create_dir_all(root.join("images/A-one")).unwrap();
        fs::create_dir_all(root.join("images/B-two")).unwrap();
        fs::write(
            root.join("metadata.json"),
            serde_json::to_vec(&json!({
                "folders": [{"id": "folder-1", "name": "Folder", "children": []}],
                "tagsGroups": [{"name": "Group", "tags": ["Tag"]}]
            }))
            .unwrap(),
        )
        .unwrap();

        for (directory, name, color, btime) in [
            ("A-one", "one", [10, 20, 30], 1_700_000_000_000u64),
            ("B-two", "two", [40, 50, 60], 1_700_000_001_000u64),
        ] {
            let item_root = root.join("images").join(directory);
            fs::write(
                item_root.join("metadata.json"),
                serde_json::to_vec(&json!({
                    "name": name,
                    "ext": "png",
                    "tags": ["Tag"],
                    "folders": ["folder-1"],
                    "isDeleted": false,
                    "url": format!("https://example.com/{name}.png"),
                    "btime": btime,
                    "mtime": btime
                }))
                .unwrap(),
            )
            .unwrap();
            fs::write(item_root.join(format!("{name}.png")), png_bytes(color)).unwrap();
        }
    }

    #[test]
    fn eagle_check_reports_items_tags_folders_and_prefix_filtering() {
        let database = TestDatabase::new();
        let root = database.config().storage_root().join("eagle.library");
        write_fixture(&root);

        let all = check_eagle_import(&root, None, false).unwrap();
        assert_eq!(all.items_total, 2);
        assert_eq!(all.tag_total, 3);
        assert_eq!(all.folder_nodes, 1);
        assert_eq!(all.tag_groups, 1);

        let prefixed = check_eagle_import(&root, Some("A-"), false).unwrap();
        assert_eq!(prefixed.items_total, 1);

        let without_tags = check_eagle_import(&root, None, true).unwrap();
        assert_eq!(without_tags.items_total, 2);
        assert_eq!(without_tags.tag_total, 0);
    }

    #[test]
    fn eagle_import_runs_in_resumable_batches_and_binds_tags() {
        let database = TestDatabase::new();
        let root = database.config().storage_root().join("eagle.library");
        write_fixture(&root);
        let tag_service = TagService::new(database.pool.clone());
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let item_tag_service = ItemTagService::new(database.pool.clone());
        let mut progress = Vec::new();
        let mut progress_callback = |current, total| progress.push((current, total));

        let (first, next, total, complete) = import_eagle_batch(
            &root,
            None,
            false,
            &tag_service,
            &item_service,
            &item_tag_service,
            1,
            0,
            1,
            || false,
            || false,
            Some(&mut progress_callback),
        )
        .unwrap();
        assert_eq!(first.items_imported, 1);
        assert_eq!((next, total, complete), (1, 2, false));
        assert_eq!(progress, vec![(0, 2), (1, 2)]);

        let (second, next, total, complete) = import_eagle_batch(
            &root,
            None,
            false,
            &tag_service,
            &item_service,
            &item_tag_service,
            1,
            next,
            1,
            || false,
            || false,
            None,
        )
        .unwrap();
        assert_eq!(second.items_imported, 1);
        assert_eq!((next, total, complete), (2, 2, true));

        let item_ids = item_service.list_item_ids().unwrap();
        assert_eq!(item_ids.len(), 2);
        for item_id in item_ids {
            let tags = item_tag_service
                .list_tags_by_item_with_creator(item_id as i64)
                .unwrap();
            assert_eq!(tags.len(), 2);
        }
    }

    #[test]
    fn eagle_import_honors_cancellation_before_writing_items() {
        let database = TestDatabase::new();
        let root = database.config().storage_root().join("eagle.library");
        write_fixture(&root);
        let tag_service = TagService::new(database.pool.clone());
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let item_tag_service = ItemTagService::new(database.pool.clone());

        let result = import_eagle_batch(
            &root,
            None,
            false,
            &tag_service,
            &item_service,
            &item_tag_service,
            1,
            0,
            10,
            || true,
            || false,
            None,
        );

        assert!(matches!(result, Err(KError::BadRequest(_))));
        assert!(item_service.list_item_ids().unwrap().is_empty());
    }

    #[test]
    fn tag_import_reports_created_existing_reactivated_duplicate_and_empty_inputs() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (revive, _) = service.ensure_tag_by_name("Revive", None, 1).unwrap();
        service.ensure_tag_by_name("Existing", None, 1).unwrap();
        service.soft_delete_tag(revive).unwrap();
        let body = serde_json::to_vec(&json!({
            "tagsGroups": [
                {"name": "Group", "tags": ["Existing", "Revive", "Dup", "Dup", " "]},
                {"name": " ", "tags": []}
            ],
            "folders": [
                {
                    "id": "folder",
                    "name": "Folder",
                    "children": [
                        {"id": "duplicate", "name": "Dup", "children": []},
                        {"id": "blank", "name": " ", "children": []}
                    ]
                }
            ]
        }))
        .unwrap();

        let stats = import_eagle_tags(&service, &body, 9).unwrap();

        assert_eq!(stats.created, 3);
        assert_eq!(stats.existing, 1);
        assert_eq!(stats.reactivated, 1);
        assert_eq!(stats.input_duplicates, 2);
        assert_eq!(stats.skipped_empty, 3);
        assert_eq!(stats.folder_nodes, 2);
        assert_eq!(stats.tag_groups, 1);
        assert_eq!(service.get_tag_id_by_name("Revive").unwrap(), Some(revive));
    }

    #[test]
    fn eagle_check_reports_deleted_missing_metadata_and_missing_files() {
        let database = TestDatabase::new();
        let root = database
            .config()
            .storage_root()
            .join("check-errors.library");
        fs::create_dir_all(root.join("images/deleted")).unwrap();
        fs::create_dir_all(root.join("images/missing-metadata")).unwrap();
        fs::create_dir_all(root.join("images/invalid-metadata")).unwrap();
        fs::create_dir_all(root.join("images/missing-file")).unwrap();
        fs::write(
            root.join("metadata.json"),
            serde_json::to_vec(&json!({"folders": [], "tagsGroups": []})).unwrap(),
        )
        .unwrap();
        fs::write(
            root.join("images/deleted/metadata.json"),
            serde_json::to_vec(&json!({
                "name": "deleted",
                "ext": "png",
                "isDeleted": true
            }))
            .unwrap(),
        )
        .unwrap();
        fs::write(
            root.join("images/invalid-metadata/metadata.json"),
            b"not-json",
        )
        .unwrap();
        fs::write(
            root.join("images/missing-file/metadata.json"),
            serde_json::to_vec(&json!({
                "name": "absent",
                "ext": "png",
                "isDeleted": false
            }))
            .unwrap(),
        )
        .unwrap();

        let stats = check_eagle_import(&root, None, false).unwrap();

        assert_eq!(stats.items_total, 4);
        assert_eq!(stats.items_skipped_deleted, 1);
        assert_eq!(stats.items_missing_metadata, 2);
        assert_eq!(stats.items_missing_file, 1);
    }

    #[test]
    fn eagle_import_counts_invalid_entries_without_aborting_the_batch() {
        let database = TestDatabase::new();
        let root = database
            .config()
            .storage_root()
            .join("import-errors.library");
        fs::create_dir_all(root.join("images/deleted")).unwrap();
        fs::create_dir_all(root.join("images/missing-metadata")).unwrap();
        fs::create_dir_all(root.join("images/missing-file")).unwrap();
        fs::write(
            root.join("metadata.json"),
            serde_json::to_vec(&json!({"folders": [], "tagsGroups": []})).unwrap(),
        )
        .unwrap();
        for (directory, deleted) in [("deleted", true), ("missing-file", false)] {
            fs::write(
                root.join("images").join(directory).join("metadata.json"),
                serde_json::to_vec(&json!({
                    "name": directory,
                    "ext": "png",
                    "isDeleted": deleted,
                    "btime": 1_700_000_000_000u64,
                    "mtime": 1_700_000_000_000u64
                }))
                .unwrap(),
            )
            .unwrap();
        }
        let tag_service = TagService::new(database.pool.clone());
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let item_tag_service = ItemTagService::new(database.pool.clone());

        let (stats, next, total, complete) = import_eagle_batch(
            &root,
            None,
            true,
            &tag_service,
            &item_service,
            &item_tag_service,
            1,
            0,
            10,
            || false,
            || false,
            None,
        )
        .unwrap();

        assert_eq!((next, total, complete), (3, 3, true));
        assert_eq!(stats.items_skipped_deleted, 1);
        assert_eq!(stats.items_missing_metadata, 1);
        assert_eq!(stats.items_missing_file, 1);
        assert_eq!(stats.items_imported, 0);
    }
}
