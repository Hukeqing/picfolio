use crate::common::response::KError;
use crate::db::DbPool;
use crate::service::common::{common_select, common_select_all, parse_datetime};
use chrono::Utc;
use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, RwLock};

#[derive(Debug, Clone, Copy)]
pub enum TagUpsert {
    Created,
    Existing,
    Reactivated,
}

#[derive(Debug, Clone, Serialize)]
pub struct Tag {
    pub id: i64,
    pub name: String,
    pub aliases: Vec<String>,
    pub parent_id: Option<i64>,
    pub creator: i32,
    pub is_delete: bool,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub created_at: chrono::DateTime<Utc>,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub updated_at: chrono::DateTime<Utc>,
}
#[derive(Debug, Clone, Serialize)]
pub struct TagTree {
    pub id: i64,
    pub name: String,
    pub aliases: Vec<String>,
    pub parent_id: Option<i64>,
    pub creator: i32,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub created_at: chrono::DateTime<Utc>,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub updated_at: chrono::DateTime<Utc>,
    pub children: Vec<TagTree>,
}
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq)]
pub struct TagDefinition {
    pub name: String,
    #[serde(deserialize_with = "required_parent")]
    pub parent_id: Option<i64>,
    pub aliases: Vec<String>,
}
fn required_parent<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<i64>, D::Error> {
    Option::<i64>::deserialize(deserializer)
}
#[derive(Debug, Clone, Serialize)]
pub struct TagMatchCandidate {
    pub id: i64,
    pub name: String,
    pub matched_by: &'static str,
}
#[derive(Debug, Clone, Serialize)]
pub struct TagMatch {
    pub term: String,
    pub status: &'static str,
    pub candidates: Vec<TagMatchCandidate>,
}

#[derive(Debug, Serialize)]
pub struct TagCover {
    pub tag_id: i64,
    pub item_id: Option<i64>,
    pub manual: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct CoverCandidate {
    created_at: Option<i64>,
    item_id: i64,
}

const VALID_MANUAL_COVER: &str = "SELECT EXISTS(
        SELECT 1 FROM item_tags it JOIN items i ON i.id = it.item_id
        WHERE it.tag_id = ?1 AND i.id = ?2 AND i.deleted_at IS NULL
          AND i.file_type BETWEEN 1 AND 7
    )";

impl Tag {
    pub fn from(row: &Row) -> Result<Tag, rusqlite::Error> {
        Ok(Tag {
            id: row.get(0)?,
            name: row.get(1)?,
            parent_id: row.get(2)?,
            creator: row.get(3)?,
            is_delete: row.get(4)?,
            created_at: parse_datetime(row, 5)?,
            updated_at: parse_datetime(row, 6)?,
            aliases: serde_json::from_str(&row.get::<_, String>("aliases")?).map_err(|error| {
                rusqlite::Error::FromSqlConversionFailure(
                    7,
                    rusqlite::types::Type::Text,
                    Box::new(error),
                )
            })?,
        })
    }
    fn definition(&self) -> TagDefinition {
        TagDefinition {
            name: self.name.clone(),
            parent_id: self.parent_id,
            aliases: self.aliases.clone(),
        }
    }
}
impl From<Tag> for TagTree {
    fn from(value: Tag) -> Self {
        Self {
            id: value.id,
            name: value.name,
            aliases: value.aliases,
            parent_id: value.parent_id,
            creator: value.creator,
            created_at: value.created_at,
            updated_at: value.updated_at,
            children: vec![],
        }
    }
}
fn db_error(error: impl std::fmt::Display) -> KError {
    KError::InternalServerError(error.to_string())
}
const TAG_SELECT: &str =
    "SELECT id, name, parent_id, creator, is_delete, created_at, updated_at, aliases FROM tags";

fn read_tag(conn: &Connection, id: i64) -> Result<Tag, KError> {
    conn.query_row(
        &format!("{TAG_SELECT} WHERE id = ?1 AND is_delete = 0"),
        [id],
        Tag::from,
    )
    .optional()
    .map_err(db_error)?
    .ok_or_else(|| KError::BadRequest("Tag not found".into()))
}
fn clean_definition(mut value: TagDefinition) -> Result<TagDefinition, KError> {
    value.name = value.name.trim().to_owned();
    if value.name.is_empty() {
        return Err(KError::BadRequest("Tag name is required".into()));
    }
    if value.aliases.len() > 100 {
        return Err(KError::BadRequest("At most 100 aliases are allowed".into()));
    }
    let mut seen = HashSet::new();
    seen.insert(value.name.clone());
    let mut aliases = Vec::new();
    for alias in value.aliases {
        let alias = alias.trim().to_owned();
        if alias.is_empty() || alias.chars().count() > 200 {
            return Err(KError::BadRequest(
                "Aliases must contain 1 to 200 characters".into(),
            ));
        }
        if seen.insert(alias.clone()) {
            aliases.push(alias);
        }
    }
    value.aliases = aliases;
    Ok(value)
}
fn validate_definition(
    conn: &Connection,
    id: Option<i64>,
    value: &TagDefinition,
) -> Result<(), KError> {
    let conflicting: bool = conn
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM tags WHERE name = ?1 AND (?2 IS NULL OR id != ?2) AND NOT (is_delete = 1 AND merged_into_id IS NOT NULL AND ?2 IS NOT NULL AND merged_into_id = ?2))",
            params![value.name, id],
            |row| row.get(0),
        )
        .map_err(db_error)?;
    if conflicting {
        return Err(KError::BadRequest("Tag name already exists".into()));
    }
    let name_is_alias: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tags, json_each(tags.aliases) alias WHERE tags.is_delete = 0 AND (?2 IS NULL OR tags.id != ?2) AND alias.value = ?1)",
        params![value.name, id], |row| row.get(0),
    ).map_err(db_error)?;
    if name_is_alias {
        return Err(KError::BadRequest("主名称不能与其他标签的别名重名".into()));
    }
    let alias_is_name: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM tags WHERE is_delete = 0 AND name IN (SELECT value FROM json_each(?1)) AND (?2 IS NULL OR id != ?2))",
        params![serde_json::to_string(&value.aliases)?, id], |row| row.get(0),
    ).map_err(db_error)?;
    if alias_is_name {
        return Err(KError::BadRequest("别名不能与其他标签的主名称重名".into()));
    }
    let mut parent = value.parent_id;
    let mut visited = HashSet::new();
    while let Some(pid) = parent {
        if Some(pid) == id || !visited.insert(pid) {
            return Err(KError::BadRequest(
                "Parent tag cannot be self or descendant".into(),
            ));
        }
        let next: Option<(Option<i64>, bool)> = conn
            .query_row(
                "SELECT parent_id, is_delete FROM tags WHERE id = ?1",
                [pid],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()
            .map_err(db_error)?;
        if let Some((next_id, false)) = next {
            parent = next_id;
        } else {
            // Existing orphaned tags remain editable without reattaching them.
            let original_parent: Option<Option<i64>> = conn
                .query_row("SELECT parent_id FROM tags WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .optional()
                .map_err(db_error)?;
            if parent == value.parent_id && original_parent != Some(value.parent_id) {
                return Err(KError::BadRequest("Parent tag not found".into()));
            }
            break;
        }
    }
    Ok(())
}
fn write_definition(tx: &Transaction, id: i64, value: &TagDefinition) -> Result<(), KError> {
    validate_definition(tx, Some(id), value)?;
    tx.execute("UPDATE tags SET name = ?1, parent_id = ?2, aliases = ?3, updated_at = ?4 WHERE id = ?5 AND is_delete = 0",
        params![value.name, value.parent_id, serde_json::to_string(&value.aliases)?, Utc::now().timestamp(), id]).map_err(db_error)?;
    Ok(())
}

#[derive(Clone)]
pub struct TagService {
    db: DbPool,
    tree_cache: Arc<RwLock<Option<Vec<TagTree>>>>,
}
#[allow(dead_code)]
impl TagService {
    pub fn new(db: DbPool) -> Self {
        Self {
            db,
            tree_cache: Arc::new(RwLock::new(None)),
        }
    }
    pub fn covers(&self, ids: &[i64]) -> Result<Vec<TagCover>, KError> {
        if ids.len() > 1000 {
            return Err(KError::BadRequest("At most 1000 tags".into()));
        }
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        // Use one read snapshot for the hierarchy, overrides, and item bindings.
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = conn.transaction().map_err(db_error)?;
        let mut overrides = HashMap::new();
        let mut children: HashMap<i64, Vec<i64>> = HashMap::new();
        {
            let mut tags = tx
                .prepare(
                    "SELECT t.id, t.parent_id, CASE WHEN t.cover_item_id IS NOT NULL AND EXISTS (
                    SELECT 1 FROM item_tags it JOIN items i ON i.id=it.item_id
                    WHERE it.tag_id=t.id AND it.item_id=t.cover_item_id
                    AND i.deleted_at IS NULL AND i.file_type BETWEEN 1 AND 7
                ) THEN t.cover_item_id END FROM tags t WHERE t.is_delete=0",
                )
                .map_err(db_error)?;
            let mut rows = tags.query([]).map_err(db_error)?;
            while let Some(row) = rows.next().map_err(db_error)? {
                let id: i64 = row.get(0).map_err(db_error)?;
                if let Some(parent_id) = row.get::<_, Option<i64>>(1).map_err(db_error)? {
                    children.entry(parent_id).or_default().push(id);
                }
                overrides.insert(id, row.get::<_, Option<i64>>(2).map_err(db_error)?);
            }
        }

        // Only automatic roots need their descendants. A child's manual choice
        // never overrides the latest real binding inherited by its parent.
        let mut pending: Vec<_> = ids
            .iter()
            .copied()
            .filter(|id| matches!(overrides.get(id), Some(None)))
            .collect();
        let mut needed = HashSet::new();
        while let Some(id) = pending.pop() {
            if needed.insert(id)
                && let Some(descendants) = children.get(&id)
            {
                pending.extend(descendants);
            }
        }

        let mut direct = HashMap::<i64, CoverCandidate>::new();
        if !needed.is_empty() {
            // Stream candidates through the (tag_id, item_id) index. Keep just
            // one per tag and avoid a temporary ORDER BY tree for each tag.
            let mut stmt = tx.prepare(
                "SELECT it.tag_id, CASE WHEN typeof(i.created_at) = 'text' THEN unixepoch(i.created_at)
                        ELSE CAST(i.created_at AS INTEGER) END, i.id
                 FROM item_tags it JOIN items i ON i.id=it.item_id
                 WHERE it.tag_id IN (SELECT value FROM json_each(?1))
                   AND i.deleted_at IS NULL AND i.file_type BETWEEN 1 AND 7"
            ).map_err(db_error)?;
            let mut rows = stmt
                .query([serde_json::to_string(&needed)?])
                .map_err(db_error)?;
            while let Some(row) = rows.next().map_err(db_error)? {
                let candidate = CoverCandidate {
                    created_at: row.get(1).map_err(db_error)?,
                    item_id: row.get(2).map_err(db_error)?,
                };
                direct
                    .entry(row.get(0).map_err(db_error)?)
                    .and_modify(|best| *best = (*best).max(candidate))
                    .or_insert(candidate);
            }
        }
        drop(tx);
        drop(conn);

        let mut newest = HashMap::new();
        let mut result = Vec::with_capacity(ids.len());
        for &id in ids {
            let Some(&manual) = overrides.get(&id) else {
                continue;
            };
            let item_id = manual.or_else(|| {
                Self::resolve_subtree_cover(id, &children, &direct, &mut newest);
                newest[&id].map(|candidate| candidate.item_id)
            });
            result.push(TagCover {
                tag_id: id,
                item_id,
                manual: manual.is_some(),
            });
        }
        Ok(result)
    }

    fn resolve_subtree_cover(
        root: i64,
        children: &HashMap<i64, Vec<i64>>,
        direct: &HashMap<i64, CoverCandidate>,
        newest: &mut HashMap<i64, Option<CoverCandidate>>,
    ) {
        let mut stack = vec![(root, false)];
        while let Some((id, children_visited)) = stack.pop() {
            let child_ids = children.get(&id).map(Vec::as_slice).unwrap_or_default();
            if !children_visited {
                if let std::collections::hash_map::Entry::Vacant(entry) = newest.entry(id) {
                    // Mark scheduled tags to prevent revisiting a cycle in legacy data.
                    entry.insert(None);
                    stack.push((id, true));
                    stack.extend(child_ids.iter().map(|&child| (child, false)));
                }
                continue;
            }
            let descendant = child_ids.iter().filter_map(|child| newest[child]).max();
            newest.insert(id, direct.get(&id).copied().max(descendant));
        }
    }

    pub fn set_cover(&self, tag_id: i64, item_id: Option<i64>) -> Result<(), KError> {
        self.mutate(|tx| {
            read_tag(tx, tag_id)?;
            if let Some(id) = item_id {
                let valid: bool = tx
                    .query_row(VALID_MANUAL_COVER, params![tag_id, id], |r| r.get(0))
                    .map_err(db_error)?;
                if !valid {
                    return Err(KError::BadRequest(
                        "Cover must be an active image associated with the tag".into(),
                    ));
                }
            }
            tx.execute(
                "UPDATE tags SET cover_item_id=?1 WHERE id=?2",
                params![item_id, tag_id],
            )
            .map_err(db_error)?;
            Ok(())
        })
    }
    // Hold the cache write lock across the transaction. A concurrent cache fill
    // cannot publish a pre-mutation snapshot after invalidation.
    fn mutate<T>(
        &self,
        action: impl FnOnce(&Transaction) -> Result<T, KError>,
    ) -> Result<T, KError> {
        let mut cache = self.tree_cache.write().map_err(db_error)?;
        let mut conn = self.db.get().map_err(db_error)?;
        let tx = crate::db::timing::immediate(&mut conn).map_err(db_error)?;
        let result = action(&tx)?;
        tx.commit().map_err(db_error)?;
        *cache = None;
        Ok(result)
    }
    pub fn insert_tag(
        &self,
        name: &str,
        parent_id: Option<i64>,
        creator: i32,
    ) -> Result<(), KError> {
        self.insert_tag_with_aliases(name, parent_id, creator, None)
    }
    pub fn insert_tag_with_aliases(
        &self,
        name: &str,
        parent_id: Option<i64>,
        creator: i32,
        aliases: Option<&[String]>,
    ) -> Result<(), KError> {
        self.upsert(name, parent_id, creator, aliases, false)
            .map(|_| ())
    }
    pub fn ensure_tag_by_name(
        &self,
        name: &str,
        parent_id: Option<i64>,
        creator: i32,
    ) -> Result<(i64, TagUpsert), KError> {
        self.upsert(name, parent_id, creator, None, true)
    }
    fn upsert(
        &self,
        name: &str,
        parent_id: Option<i64>,
        creator: i32,
        aliases: Option<&[String]>,
        ensure: bool,
    ) -> Result<(i64, TagUpsert), KError> {
        self.mutate(|tx| {
            let name = name.trim();
            // Preserve the existing manual creation parent validation.
            if !ensure { if let Some(pid) = parent_id { read_tag(tx, pid)?; } }
            let existing = tx.query_row(&format!("{TAG_SELECT} WHERE name = ?1 ORDER BY is_delete, id LIMIT 1"), [name], Tag::from).optional().map_err(db_error)?;
            if let Some(tag) = existing {
                if !tag.is_delete {
                    return if ensure { Ok((tag.id, TagUpsert::Existing)) } else { Err(KError::BadRequest("Tag name already exists".into())) };
                }
                let value = clean_definition(TagDefinition { name: name.into(), parent_id: if ensure { tag.parent_id } else { parent_id }, aliases: aliases.map(<[String]>::to_vec).unwrap_or(tag.aliases) })?;
                validate_definition(tx, Some(tag.id), &value)?;
                tx.execute("UPDATE tags SET is_delete = 0, merged_into_id = NULL, parent_id = ?1, aliases = ?2, creator = ?3, updated_at = ?4 WHERE id = ?5",
                    params![value.parent_id, serde_json::to_string(&value.aliases)?, if ensure { tag.creator } else { creator }, Utc::now().timestamp(), tag.id]).map_err(db_error)?;
                return Ok((tag.id, TagUpsert::Reactivated));
            }
            let value = clean_definition(TagDefinition { name: name.into(), parent_id, aliases: aliases.unwrap_or(&[]).to_vec() })?;
            validate_definition(tx, None, &value)?;
            let now = Utc::now().timestamp();
            tx.execute("INSERT INTO tags (name, parent_id, creator, is_delete, created_at, updated_at, aliases) VALUES (?1, ?2, ?3, 0, ?4, ?4, ?5)",
                params![value.name, value.parent_id, creator, now, serde_json::to_string(&value.aliases)?]).map_err(db_error)?;
            Ok((tx.last_insert_rowid(), TagUpsert::Created))
        })
    }
    pub fn get_tag_creator_by_id(&self, id: i64) -> Result<i32, KError> {
        common_select(
            self.db.clone(),
            "SELECT creator FROM tags WHERE id = ?1",
            [id],
            |row| row.get(0),
        )
        .map_err(|_| KError::BadRequest("Tag not found".into()))
    }
    pub fn update_definition(
        &self,
        id: i64,
        value: TagDefinition,
        expected: TagDefinition,
    ) -> Result<(), KError> {
        let value = clean_definition(value)?;
        self.mutate(|tx| {
            if read_tag(tx, id)?.definition() != expected {
                return Err(KError::Conflict(
                    "标签已被修改，请重新打开编辑后重试".into(),
                ));
            }
            write_definition(tx, id, &value)
        })
    }
    pub fn append_alias(&self, id: i64, alias: &str) -> Result<(), KError> {
        self.mutate(|tx| {
            let mut value = read_tag(tx, id)?.definition();
            let alias = alias.trim();
            if alias.is_empty() || alias.chars().count() > 200 {
                return Err(KError::BadRequest(
                    "Aliases must contain 1 to 200 characters".into(),
                ));
            }
            if value.name == alias || value.aliases.iter().any(|a| a == alias) {
                return Ok(());
            }
            value.aliases.push(alias.to_owned());
            write_definition(tx, id, &clean_definition(value)?)
        })
    }
    pub fn update_parents_batch(
        &self,
        ids: &[i64],
        parent_id: Option<i64>,
        actor_id: i32,
        manage_all: bool,
    ) -> Result<(), KError> {
        let ids: HashSet<i64> = ids.iter().copied().collect();
        if ids.is_empty() || ids.len() > 1000 || ids.iter().any(|id| *id <= 0) {
            return Err(KError::BadRequest("请选择 1–1000 个标签".into()));
        }
        self.mutate(|tx| {
            if let Some(parent) = parent_id { read_tag(tx, parent)?; }
            // Validate every target against the original tree before writing anything.
            for id in &ids {
                let tag = read_tag(tx, *id)?;
                if !manage_all && tag.creator != actor_id { return Err(KError::Forbidden); }
                let mut value = tag.definition();
                value.parent_id = parent_id;
                validate_definition(tx, Some(*id), &value)?;
            }
            for id in &ids {
                tx.execute("UPDATE tags SET parent_id = ?1, updated_at = ?2 WHERE id = ?3 AND is_delete = 0",
                    params![parent_id, Utc::now().timestamp(), id]).map_err(db_error)?;
            }
            Ok(())
        })
    }
    pub fn merge_tags(
        &self,
        ids: &[i64],
        target_id: i64,
        actor_id: i32,
        manage_all: bool,
    ) -> Result<(), KError> {
        let mut ids = ids.to_vec();
        ids.sort_unstable();
        ids.dedup();
        if ids.len() < 2
            || ids.len() > 1000
            || ids.iter().any(|id| *id <= 0)
            || !ids.contains(&target_id)
        {
            return Err(KError::BadRequest(
                "请选择 2–1000 个标签，并从中选择保留的标签".into(),
            ));
        }
        self.mutate(|tx| {
            let tags = ids.iter().map(|id| read_tag(tx, *id)).collect::<Result<Vec<_>, _>>()?;
            if !manage_all && tags.iter().any(|tag| tag.creator != actor_id) { return Err(KError::Forbidden); }
            let mut target = read_tag(tx, target_id)?.definition();
            let sources: Vec<i64> = ids.iter().copied().filter(|id| *id != target_id).collect();
            let source_set: HashSet<i64> = sources.iter().copied().collect();
            // Lift a retained descendant above the highest merged ancestor first.
            let mut cursor = target.parent_id;
            let mut visited = HashSet::new();
            while let Some(id) = cursor {
                if id == target_id || !visited.insert(id) { return Err(KError::BadRequest("标签层级存在循环".into())); }
                let ancestor: Option<(Option<i64>, bool)> = tx.query_row("SELECT parent_id, is_delete FROM tags WHERE id = ?1", [id], |row| Ok((row.get(0)?, row.get(1)?))).optional().map_err(db_error)?;
                let Some((parent, false)) = ancestor else { break; };
                if source_set.contains(&id) { target.parent_id = parent; }
                cursor = parent;
            }
            let mut seen = HashSet::from([target.name.clone()]);
            target.aliases = tags.iter().flat_map(|tag| tag.aliases.iter().chain(std::iter::once(&tag.name))).filter_map(|alias| {
                let alias = alias.trim().to_owned();
                seen.insert(alias.clone()).then_some(alias)
            }).collect();
            target = clean_definition(target)?;
            let source_json = serde_json::to_string(&sources)?;
            let now = Utc::now().timestamp();
            tx.execute("UPDATE tags SET is_delete = 1, merged_into_id = ?3, updated_at = ?1 WHERE id IN (SELECT value FROM json_each(?2))", params![now, source_json, target_id]).map_err(db_error)?;
            tx.execute("UPDATE tags SET merged_into_id = ?1 WHERE is_delete = 1 AND merged_into_id IN (SELECT value FROM json_each(?2))", params![target_id, source_json]).map_err(db_error)?;
            write_definition(tx, target_id, &target)?;
            tx.execute("UPDATE tags SET parent_id = ?1, updated_at = ?2 WHERE is_delete = 0 AND id != ?1 AND parent_id IN (SELECT value FROM json_each(?3))", params![target_id, now, source_json]).map_err(db_error)?;
            tx.execute("INSERT OR IGNORE INTO item_tags (item_id, tag_id, creator, created_at) SELECT item_id, ?1, creator, created_at FROM item_tags WHERE tag_id IN (SELECT value FROM json_each(?2)) ORDER BY id", params![target_id, source_json]).map_err(db_error)?;
            tx.execute("DELETE FROM item_tags WHERE tag_id IN (SELECT value FROM json_each(?1))", [&source_json]).map_err(db_error)?;
            // Keep saved intake choices usable on retry and in history.
            tx.execute("UPDATE intakes SET import_options_json = json_set(import_options_json, '$.selected_tag_ids',
                (SELECT json_group_array(tag_id) FROM (SELECT DISTINCT CASE WHEN value IN (SELECT value FROM json_each(?1)) THEN ?2 ELSE value END AS tag_id FROM json_each(intakes.import_options_json, '$.selected_tag_ids')))),
                state_version = state_version + 1, updated_at = ?3
                WHERE EXISTS (SELECT 1 FROM json_each(intakes.import_options_json, '$.selected_tag_ids') WHERE value IN (SELECT value FROM json_each(?1)))", params![source_json, target_id, now]).map_err(db_error)?;
            Ok(())
        })
    }
    pub fn soft_delete_tag(&self, id: i64) -> Result<(), KError> {
        self.mutate(|tx| {
            tx.execute(
                "UPDATE tags SET is_delete = 1, updated_at = ?1 WHERE id = ?2",
                params![Utc::now().timestamp(), id],
            )
            .map_err(db_error)?;
            Ok(())
        })
    }
    pub fn get_tag_id_by_name(&self, name: &str) -> Result<Option<i64>, KError> {
        let mut rows = common_select_all(
            self.db.clone(),
            "SELECT id FROM tags WHERE name = ?1 AND is_delete = 0 LIMIT 1",
            [name],
            |row| row.get::<_, i64>(0),
        )?;
        Ok(rows.pop())
    }
    pub fn list_tags(&self) -> Result<Vec<TagTree>, KError> {
        if let Some(tree) = self.tree_cache.read().map_err(db_error)?.as_ref() {
            return Ok(tree.clone());
        }
        let mut cache = self.tree_cache.write().map_err(db_error)?;
        if let Some(tree) = cache.as_ref() {
            return Ok(tree.clone());
        }
        let tags = common_select_all(
            self.db.clone(),
            &format!("{TAG_SELECT} WHERE is_delete = 0 ORDER BY created_at DESC"),
            [],
            Tag::from,
        )?;
        let tree = Self::build_tag_tree(tags);
        *cache = Some(tree.clone());
        Ok(tree)
    }
    pub fn match_terms(&self, terms: &[String]) -> Result<Vec<TagMatch>, KError> {
        if terms.len() > 100
            || terms
                .iter()
                .any(|t| t.trim().is_empty() || t.chars().count() > 200)
        {
            return Err(KError::BadRequest(
                "Provide at most 100 nonempty terms of at most 200 characters".into(),
            ));
        }
        fn index(nodes: &[TagTree], lookup: &mut HashMap<String, Vec<TagMatchCandidate>>) {
            for node in nodes {
                let mut seen = HashSet::new();
                for (term, by) in std::iter::once((&node.name, "name"))
                    .chain(node.aliases.iter().map(|a| (a, "alias")))
                {
                    if seen.insert(term.trim()) {
                        lookup
                            .entry(term.trim().to_owned())
                            .or_default()
                            .push(TagMatchCandidate {
                                id: node.id,
                                name: node.name.clone(),
                                matched_by: by,
                            });
                    }
                }
                index(&node.children, lookup);
            }
        }
        let mut lookup = HashMap::new();
        index(&self.list_tags()?, &mut lookup);
        Ok(terms
            .iter()
            .map(|term| {
                let candidates = lookup.get(term.trim()).cloned().unwrap_or_default();
                TagMatch {
                    term: term.clone(),
                    status: match candidates.len() {
                        0 => "unmatched",
                        _ => "matched",
                    },
                    candidates,
                }
            })
            .collect())
    }
    fn build_tag_tree(tags: Vec<Tag>) -> Vec<TagTree> {
        let mut grouped: HashMap<Option<i64>, Vec<Tag>> = HashMap::new();
        let mut id_set = std::collections::HashSet::new();

        for tag in &tags {
            id_set.insert(tag.id);
        }

        for tag in tags {
            let parent_key = match tag.parent_id {
                Some(pid) if id_set.contains(&pid) => Some(pid),
                _ => None,
            };
            grouped.entry(parent_key).or_default().push(tag);
        }

        Self::build_children(None, &mut grouped)
    }

    fn build_children(
        parent_id: Option<i64>,
        grouped: &mut HashMap<Option<i64>, Vec<Tag>>,
    ) -> Vec<TagTree> {
        let Some(children) = grouped.remove(&parent_id) else {
            return vec![];
        };

        let mut result = Vec::with_capacity(children.len());
        for tag in children {
            let id = tag.id;
            let mut node = TagTree::from(tag);
            node.children = Self::build_children(Some(id), grouped);
            result.push(node);
        }

        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;

    #[test]
    fn cover_tracks_latest_and_validates_manual_selection() {
        use crate::common::file_type::FileType;
        let db = TestDatabase::new();
        let tag = db.insert_tag("cover");
        let first = db.insert_item("first", FileType::PNG);
        let second = db.insert_item("second", FileType::JPEG);
        let video = db.insert_item("video", FileType::MP4);
        let unrelated = db.insert_item("unrelated", FileType::PNG);
        db.bind_tag(first, tag);
        db.bind_tag(second, tag);
        db.bind_tag(video, tag);
        let service = TagService::new(db.pool.clone());
        assert_eq!(service.covers(&[tag]).unwrap()[0].item_id, Some(second));
        assert!(service.set_cover(tag, Some(video)).is_err());
        assert!(service.set_cover(tag, Some(unrelated)).is_err());
        service.set_cover(tag, Some(first)).unwrap();
        let cover = service.covers(&[tag]).unwrap().remove(0);
        assert_eq!(cover.item_id, Some(first));
        assert!(cover.manual);
        db.pool
            .get()
            .unwrap()
            .execute("UPDATE items SET deleted_at=1 WHERE id=?1", [first])
            .unwrap();
        let cover = service.covers(&[tag]).unwrap().remove(0);
        assert_eq!(cover.item_id, Some(second));
        assert!(!cover.manual);
        service.set_cover(tag, None).unwrap();
        db.pool
            .get()
            .unwrap()
            .execute(
                "DELETE FROM item_tags WHERE item_id=?1 AND tag_id=?2",
                params![second, tag],
            )
            .unwrap();
        assert_eq!(service.covers(&[tag]).unwrap()[0].item_id, None);
    }

    #[test]
    fn automatic_covers_include_all_descendants_without_inheriting_manual_overrides() {
        use crate::common::file_type::FileType;
        let db = TestDatabase::new();
        let service = TagService::new(db.pool.clone());
        let root = db.insert_tag("root");
        let child = db.insert_tag("child");
        let leaf = db.insert_tag("leaf");
        let other_root = db.insert_tag("other-root");
        edit_definition(&service, child, |value| value.parent_id = Some(root)).unwrap();
        edit_definition(&service, leaf, |value| value.parent_id = Some(child)).unwrap();

        let root_item = db.insert_item("direct", FileType::PNG);
        let leaf_manual = db.insert_item("manual", FileType::PNG);
        let leaf_latest = db.insert_item("latest", FileType::PNG);
        let video = db.insert_item("video", FileType::MP4);
        db.bind_tag(root_item, root);
        db.bind_tag(leaf_manual, leaf);
        db.bind_tag(leaf_latest, leaf);
        db.bind_tag(video, leaf);
        let conn = db.pool.get().unwrap();
        conn.execute(
            "UPDATE items SET created_at = '2025-01-01 00:00:00' WHERE id IN (?1, ?2)",
            [root_item, leaf_manual],
        )
        .unwrap();
        conn.execute(
            "UPDATE items SET created_at = 1735689600 WHERE id IN (?1, ?2)",
            [leaf_latest, video],
        )
        .unwrap();
        drop(conn);
        service.set_cover(leaf, Some(leaf_manual)).unwrap();
        assert!(service.set_cover(root, Some(leaf_latest)).is_err());

        let covers = |ids: &[i64]| {
            service
                .covers(ids)
                .unwrap()
                .into_iter()
                .map(|cover| (cover.tag_id, cover.item_id, cover.manual))
                .collect::<Vec<_>>()
        };
        assert_eq!(
            covers(&[child, root, leaf, child, other_root, i64::MAX]),
            vec![
                (child, Some(leaf_latest), false),
                (root, Some(leaf_latest), false),
                (leaf, Some(leaf_manual), true),
                (child, Some(leaf_latest), false),
                (other_root, None, false),
            ]
        );

        service.set_cover(root, Some(root_item)).unwrap();
        assert_eq!(covers(&[root]), vec![(root, Some(root_item), true)]);
        db.pool
            .get()
            .unwrap()
            .execute("UPDATE items SET deleted_at = 1 WHERE id = ?1", [root_item])
            .unwrap();
        assert_eq!(covers(&[root]), vec![(root, Some(leaf_latest), false)]);
        service.soft_delete_tag(child).unwrap();
        assert_eq!(covers(&[root, child]), vec![(root, None, false)]);
        edit_definition(&service, leaf, |value| value.parent_id = Some(other_root)).unwrap();
        assert_eq!(
            covers(&[other_root, leaf]),
            vec![
                (other_root, Some(leaf_latest), false),
                (leaf, Some(leaf_manual), true)
            ]
        );
    }

    #[test]
    fn cover_queries_are_constant_for_many_descendants() {
        use rusqlite::trace::{TraceEvent, TraceEventCodes};
        thread_local! { static READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }
        let db = TestDatabase::new();
        let pool = crate::db::DbPool::builder()
            .max_size(1)
            .build(crate::db::SqliteManager::new(
                db.config().storage_root().join("database.db"),
            ))
            .unwrap();
        let conn = pool.get().unwrap();
        conn.execute_batch(
            "WITH RECURSIVE t(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM t WHERE n<1100)
            INSERT INTO tags(id,name,creator,is_delete,parent_id,created_at,updated_at)
            SELECT n,'tag'||n,1,0,CASE WHEN n>1 THEN 1 END,1,1 FROM t;",
        )
        .unwrap();
        let photo = db.insert_item("leaf", crate::common::file_type::FileType::PNG);
        db.bind_tag(photo, 1100);
        conn.trace_v2(
            TraceEventCodes::SQLITE_TRACE_PROFILE,
            Some(|event| {
                if let TraceEvent::Profile(stmt, _) = event
                    && stmt.sql().starts_with("SELECT ")
                    && stmt.sql() != "SELECT 1"
                {
                    READS.set(READS.get() + 1);
                }
            }),
        );
        drop(conn);
        let service = TagService::new(pool);
        let result = service.covers(&[1, 1100, 1]).unwrap();
        assert_eq!(result.len(), 3);
        assert!(result.iter().all(|c| c.item_id == Some(photo)));
        assert_eq!(READS.get(), 2);
    }

    fn edit_definition(
        service: &TagService,
        id: i64,
        edit: impl FnOnce(&mut TagDefinition),
    ) -> Result<(), KError> {
        let expected = read_tag(&service.db.get().unwrap(), id)?.definition();
        let mut next = expected.clone();
        edit(&mut next);
        service.update_definition(id, next, expected)
    }

    fn definition(service: &TagService, id: i64) -> TagDefinition {
        read_tag(&service.db.get().unwrap(), id)
            .unwrap()
            .definition()
    }

    #[test]
    fn swapping_name_and_alias_is_atomic_and_keeps_parent_and_item_bindings() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let parent = database.insert_tag("parent");
        service
            .insert_tag_with_aliases(
                "main",
                Some(parent),
                1,
                Some(&["alias".into(), "other".into()]),
            )
            .unwrap();
        let id = service.get_tag_id_by_name("main").unwrap().unwrap();
        let item = database.insert_item("image", crate::common::file_type::FileType::PNG);
        database.bind_tag(item, id);
        let before = definition(&service, id);
        service
            .update_definition(
                id,
                TagDefinition {
                    name: "alias".into(),
                    aliases: vec!["main".into(), "other".into()],
                    ..before.clone()
                },
                before.clone(),
            )
            .unwrap();
        let current = definition(&service, id);
        assert_eq!(current.name, "alias");
        assert_eq!(current.parent_id, Some(parent));
        assert_eq!(current.aliases, vec!["main", "other"]);
        assert_eq!(
            database
                .pool
                .get()
                .unwrap()
                .query_row(
                    "SELECT tag_id FROM item_tags WHERE item_id = ?1",
                    [item],
                    |row| row.get::<_, i64>(0)
                )
                .unwrap(),
            id
        );
        let matches = service
            .match_terms(&["main".into(), "alias".into()])
            .unwrap();
        assert!(matches.iter().all(|entry| entry.candidates[0].id == id));
        assert!(matches!(
            service.update_definition(id, before.clone(), before),
            Err(KError::Conflict(_))
        ));
        assert_eq!(definition(&service, id), current);
    }

    #[test]
    fn aliases_round_trip_and_atomic_edit_preserve_metadata_on_conflicts() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (id, _) = service.ensure_tag_by_name("初音未来", None, 1).unwrap();
        let before = definition(&service, id);
        service.list_tags().unwrap();
        let edited = TagDefinition {
            aliases: vec![
                " 初音ミク ".into(),
                "初音ミク".into(),
                "Hatsune Miku".into(),
                "初音未来".into(),
            ],
            ..before.clone()
        };
        service
            .update_definition(id, edited, before.clone())
            .unwrap();
        assert_eq!(
            service.list_tags().unwrap()[0].aliases,
            vec!["初音ミク", "Hatsune Miku"]
        );
        assert!(matches!(
            service.update_definition(id, before.clone(), before),
            Err(KError::Conflict(_))
        ));
        let old = definition(&service, id);
        let bad = TagDefinition {
            name: "renamed".into(),
            parent_id: Some(id),
            aliases: vec![],
        };
        assert!(service.update_definition(id, bad, old.clone()).is_err());
        assert_eq!(definition(&service, id), old);
        edit_definition(&service, id, |value| value.name = "Miku".into()).unwrap();
        edit_definition(&service, id, |value| value.parent_id = None).unwrap();
        assert_eq!(definition(&service, id).aliases, old.aliases);
        let old = definition(&service, id);
        service
            .update_definition(
                id,
                TagDefinition {
                    aliases: vec![],
                    ..old.clone()
                },
                old,
            )
            .unwrap();
        assert!(service.list_tags().unwrap()[0].aliases.is_empty());
    }

    #[test]
    fn shared_aliases_match_multiple_tags_but_cannot_collide_with_names() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (first, _) = service.ensure_tag_by_name("first", None, 1).unwrap();
        let (second, _) = service.ensure_tag_by_name("second", None, 1).unwrap();
        service.append_alias(first, " Miku ").unwrap();
        service.append_alias(first, "Miku").unwrap();
        service.append_alias(second, "Miku").unwrap();
        assert_eq!(definition(&service, first).aliases, vec!["Miku"]);
        assert!(service.append_alias(first, "second").is_err());
        assert!(service.ensure_tag_by_name("Miku", None, 1).is_err());
        assert!(service.insert_tag("Miku", None, 1).is_err());
        assert!(edit_definition(&service, first, |value| value.name = "Miku".into()).is_err());
        let original = definition(&service, first);
        assert!(
            service
                .update_definition(
                    first,
                    TagDefinition {
                        name: "new".into(),
                        parent_id: None,
                        aliases: vec!["second".into()]
                    },
                    original.clone()
                )
                .is_err()
        );
        assert_eq!(definition(&service, first).name, original.name);
        assert_eq!(definition(&service, first).aliases, original.aliases);
        let terms = ["Miku", " Miku ", "miku", "Ｍｉｋｕ", "first", "second"].map(String::from);
        let matches = service.match_terms(&terms).unwrap();
        assert_eq!(matches[0].candidates.len(), 2);
        assert_eq!(matches[1].candidates.len(), 2);
        assert_eq!(matches[2].status, "unmatched");
        assert_eq!(matches[3].status, "unmatched");
        assert_eq!(matches[4].candidates.len(), 1);
        assert_eq!(matches[5].candidates.len(), 1);
        service.soft_delete_tag(first).unwrap();
        assert_eq!(
            service.match_terms(&terms[..1]).unwrap()[0]
                .candidates
                .len(),
            1
        );
        service.ensure_tag_by_name("first", None, 1).unwrap();
        assert_eq!(
            service.match_terms(&terms[..1]).unwrap()[0]
                .candidates
                .len(),
            2
        );
        service.soft_delete_tag(first).unwrap();
        service.insert_tag("first", None, 1).unwrap();
        assert_eq!(
            service.match_terms(&terms[..1]).unwrap()[0]
                .candidates
                .len(),
            2
        );
        assert!(service.append_alias(second, " ").is_err());
        assert!(service.append_alias(second, &"a".repeat(201)).is_err());
        assert!(service.match_terms(&vec!["x".into(); 101]).is_err());
    }

    #[test]
    fn concurrent_shared_aliases_do_not_overwrite_and_cache_remains_fresh() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (a, _) = service.ensure_tag_by_name("a", None, 1).unwrap();
        let (b, _) = service.ensure_tag_by_name("b", None, 1).unwrap();
        let barrier = Arc::new(std::sync::Barrier::new(3));
        let handles: Vec<_> = [a, b]
            .into_iter()
            .map(|id| {
                let independent = TagService::new(database.pool.clone());
                let barrier = barrier.clone();
                std::thread::spawn(move || {
                    barrier.wait();
                    independent.append_alias(id, "shared")
                })
            })
            .collect();
        barrier.wait();
        assert_eq!(
            handles
                .into_iter()
                .map(|h| h.join().unwrap())
                .filter(Result::is_ok)
                .count(),
            2
        );
        let cache_service = service.clone();
        let reader = std::thread::spawn(move || {
            for _ in 0..50 {
                cache_service.list_tags().unwrap();
            }
        });
        service.append_alias(a, "fresh").unwrap();
        reader.join().unwrap();
        let tree = service.list_tags().unwrap();
        assert!(
            tree.iter()
                .find(|tag| tag.id == a)
                .unwrap()
                .aliases
                .contains(&"fresh".into())
        );
    }

    #[test]
    fn matching_returns_all_shared_candidates_and_rejects_bad_alias_json() {
        let database = TestDatabase::new();
        let a = database.insert_tag("a");
        let b = database.insert_tag("b");
        let conn = database.pool.get().unwrap();
        for id in [a, b] {
            conn.execute(
                "UPDATE tags SET aliases = '[\"legacy\"]' WHERE id = ?1",
                [id],
            )
            .unwrap();
        }
        let service = TagService::new(database.pool.clone());
        let matches = service.match_terms(&["legacy".into()]).unwrap();
        assert_eq!(matches[0].status, "matched");
        assert_eq!(matches[0].candidates.len(), 2);
        conn.execute("UPDATE tags SET aliases = 'broken' WHERE id = ?1", [a])
            .unwrap();
        assert!(TagService::new(database.pool.clone()).list_tags().is_err());
    }

    #[test]
    fn ensure_tag_creates_reuses_and_reactivates_the_same_tag() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());

        let (created_id, created) = service.ensure_tag_by_name("topic", None, 1).unwrap();
        assert!(matches!(created, TagUpsert::Created));

        let (existing_id, existing) = service.ensure_tag_by_name("topic", None, 2).unwrap();
        assert_eq!(existing_id, created_id);
        assert!(matches!(existing, TagUpsert::Existing));

        service.soft_delete_tag(created_id).unwrap();
        let (reactivated_id, reactivated) = service.ensure_tag_by_name("topic", None, 3).unwrap();
        assert_eq!(reactivated_id, created_id);
        assert!(matches!(reactivated, TagUpsert::Reactivated));
        assert_eq!(
            service.get_tag_id_by_name("topic").unwrap(),
            Some(created_id)
        );
    }

    #[test]
    fn merge_tags_unions_aliases_bindings_and_saved_intake_choices() {
        let db = crate::test_support::TestDatabase::new();
        let service = TagService::new(db.pool.clone());
        let keep = db.insert_tag("keep");
        let source = db.insert_tag("source");
        let other = db.insert_tag("other");
        service.append_alias(keep, "shared").unwrap();
        service.append_alias(source, "shared").unwrap();
        service.append_alias(source, "extra").unwrap();
        let item = db.insert_item("image", crate::common::file_type::FileType::JPEG);
        let second = db.insert_item("second", crate::common::file_type::FileType::JPEG);
        db.bind_tag(item, keep);
        db.bind_tag(item, source);
        db.bind_tag(second, source);
        db.bind_tag(second, other);
        let conn = db.pool.get().unwrap();
        conn.execute("UPDATE items SET deleted_at = 1 WHERE id = ?1", [second])
            .unwrap();
        let options =
            serde_json::json!({"selected_tag_ids": [source, keep, other], "group_mode": "diff"})
                .to_string();
        conn.execute("INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, import_options_json, created_at, updated_at) VALUES (1, 'pixiv', 'example', 'https://www.pixiv.net/artworks/1', 'failed', ?1, 1, 1)", [options]).unwrap();
        // Warm the tree before merging so the assertion also checks invalidation.
        service.list_tags().unwrap();
        service
            .merge_tags(&[source, keep, source], keep, 1, false)
            .unwrap();
        assert_eq!(db.item_tag_ids(item), vec![keep]);
        assert_eq!(db.item_tag_ids(second), vec![keep, other]);
        assert!(service.get_tag_id_by_name("source").unwrap().is_none());
        let tree = service.list_tags().unwrap();
        let target = tree.iter().find(|tag| tag.id == keep).unwrap();
        assert_eq!(target.name, "keep");
        assert_eq!(target.aliases, vec!["shared", "extra", "source"]);
        let (raw, version): (String, i64) = conn
            .query_row(
                "SELECT import_options_json, state_version FROM intakes",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        let saved: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let ids: HashSet<i64> = saved["selected_tag_ids"]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_i64().unwrap())
            .collect();
        assert_eq!(ids, HashSet::from([keep, other]));
        assert_eq!(saved["selected_tag_ids"].as_array().unwrap().len(), 2);
        assert_eq!(saved["group_mode"], "diff");
        assert_eq!(version, 1);
    }

    #[test]
    fn merged_names_remain_editable_aliases_and_follow_subsequent_merges() {
        let db = crate::test_support::TestDatabase::new();
        let service = TagService::new(db.pool.clone());
        let a = db.insert_tag("a");
        let b = db.insert_tag("b");
        let c = db.insert_tag("c");
        let deleted = db.insert_tag("deleted");
        service.soft_delete_tag(deleted).unwrap();
        service.merge_tags(&[a, b], b, 1, true).unwrap();
        service.append_alias(b, "extra").unwrap();
        service.append_alias(b, "deleted").unwrap();
        assert!(service.insert_tag("deleted", None, 1).is_err());
        assert!(service.append_alias(b, "c").is_err());
        assert!(service.insert_tag("a", None, 1).is_err());
        let expected = read_tag(&db.pool.get().unwrap(), b).unwrap().definition();
        let promoted = TagDefinition {
            name: "a".into(),
            aliases: vec!["b".into(), "extra".into()],
            ..expected.clone()
        };
        service.update_definition(b, promoted, expected).unwrap();
        assert_eq!(
            service.ensure_tag_by_name("deleted", None, 1).unwrap().0,
            deleted
        );
        assert_eq!(service.ensure_tag_by_name("a", None, 1).unwrap().0, b);
        service.merge_tags(&[b, c], c, 1, true).unwrap();
        service.append_alias(c, "after-merge").unwrap();
        let target = service
            .list_tags()
            .unwrap()
            .into_iter()
            .find(|tag| tag.id == c)
            .unwrap();
        assert_eq!(
            target.aliases.into_iter().collect::<HashSet<_>>(),
            HashSet::from([
                "a".to_string(),
                "b".to_string(),
                "extra".to_string(),
                "after-merge".to_string()
            ])
        );
        let conn = db.pool.get().unwrap();
        for source in [a, b] {
            let into: i64 = conn
                .query_row(
                    "SELECT merged_into_id FROM tags WHERE id = ?1 AND is_delete = 1",
                    [source],
                    |row| row.get(0),
                )
                .unwrap();
            assert_eq!(into, c);
        }
    }

    #[test]
    fn failed_merge_rolls_back_deleted_tags_aliases_and_migrated_bindings() {
        let db = crate::test_support::TestDatabase::new();
        let service = TagService::new(db.pool.clone());
        let keep = db.insert_tag("keep");
        let source = db.insert_tag("source");
        service.append_alias(source, "extra").unwrap();
        let item = db.insert_item("image", crate::common::file_type::FileType::JPEG);
        db.bind_tag(item, source);
        db.pool.get().unwrap().execute_batch("CREATE TRIGGER reject_binding_delete BEFORE DELETE ON item_tags BEGIN SELECT RAISE(ABORT, 'blocked'); END;").unwrap();
        assert!(service.merge_tags(&[keep, source], keep, 1, true).is_err());
        assert!(service.get_tag_id_by_name("source").unwrap().is_some());
        assert_eq!(db.item_tag_ids(item), vec![source]);
        assert!(
            service
                .list_tags()
                .unwrap()
                .iter()
                .find(|tag| tag.id == keep)
                .unwrap()
                .aliases
                .is_empty()
        );
    }

    #[test]
    fn merging_ancestor_into_descendant_reparents_children_without_cycles() {
        let db = crate::test_support::TestDatabase::new();
        let service = TagService::new(db.pool.clone());
        let root = db.insert_tag("root");
        let source = db.insert_tag("source");
        let middle = db.insert_tag("middle");
        let keep = db.insert_tag("keep");
        let leaf = db.insert_tag("leaf");
        edit_definition(&service, source, |value| value.parent_id = Some(root)).unwrap();
        edit_definition(&service, middle, |value| value.parent_id = Some(source)).unwrap();
        edit_definition(&service, keep, |value| value.parent_id = Some(middle)).unwrap();
        edit_definition(&service, leaf, |value| value.parent_id = Some(source)).unwrap();
        service.merge_tags(&[source, keep], keep, 1, true).unwrap();
        let conn = db.pool.get().unwrap();
        let parent = |id| {
            conn.query_row("SELECT parent_id FROM tags WHERE id = ?1", [id], |row| {
                row.get::<_, Option<i64>>(0)
            })
            .unwrap()
        };
        assert_eq!(parent(keep), Some(root));
        assert_eq!(parent(middle), Some(keep));
        assert_eq!(parent(leaf), Some(keep));
        let tree = service.list_tags().unwrap();
        assert_eq!(tree[0].children[0].id, keep);
        assert_eq!(tree[0].children[0].children.len(), 2);
    }

    #[test]
    fn merging_tags_rejects_permissions_missing_tags_and_alias_overflow_atomically() {
        let db = crate::test_support::TestDatabase::new();
        let service = TagService::new(db.pool.clone());
        let a = db.insert_tag("a");
        let b = db.insert_tag("b");
        let item = db.insert_item("image", crate::common::file_type::FileType::JPEG);
        db.bind_tag(item, b);
        assert!(matches!(
            service.merge_tags(&[a, b], a, 2, false),
            Err(KError::Forbidden)
        ));
        assert!(service.merge_tags(&[a, b], 999999, 1, true).is_err());
        assert!(service.merge_tags(&[a, 999999], a, 1, true).is_err());
        assert!(service.merge_tags(&[a, a], a, 1, true).is_err());
        let conn = db.pool.get().unwrap();
        let aliases: Vec<String> = (0..100).map(|i| format!("alias-{i}")).collect();
        conn.execute(
            "UPDATE tags SET aliases = ?1 WHERE id = ?2",
            params![serde_json::to_string(&aliases).unwrap(), a],
        )
        .unwrap();
        service.append_alias(b, "extra").unwrap();
        assert!(service.merge_tags(&[a, b], a, 1, true).is_err());
        assert!(service.get_tag_id_by_name("b").unwrap().is_some());
        assert_eq!(db.item_tag_ids(item), vec![b]);
        service.soft_delete_tag(b).unwrap();
        assert!(service.merge_tags(&[a, b], a, 1, true).is_err());
    }

    #[test]
    fn batch_parent_updates_are_atomic_and_check_every_owner_and_cycle() {
        let database = crate::test_support::TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        service.insert_tag("a", None, 10).unwrap();
        service.insert_tag("b", None, 20).unwrap();
        service.insert_tag("target", None, 10).unwrap();
        let a = service.get_tag_id_by_name("a").unwrap().unwrap();
        let b = service.get_tag_id_by_name("b").unwrap().unwrap();
        let target = service.get_tag_id_by_name("target").unwrap().unwrap();
        let parent_of = |id| -> Option<i64> {
            database
                .pool
                .get()
                .unwrap()
                .query_row("SELECT parent_id FROM tags WHERE id = ?1", [id], |row| {
                    row.get(0)
                })
                .unwrap()
        };
        assert!(matches!(
            service.update_parents_batch(&[a, b], Some(target), 10, false),
            Err(KError::Forbidden)
        ));
        assert_eq!(parent_of(a), None);
        assert_eq!(parent_of(b), None);
        assert!(
            service
                .update_parents_batch(&[a, i64::MAX], Some(target), 10, true)
                .is_err()
        );
        assert_eq!(parent_of(a), None);
        edit_definition(&service, target, |value| value.parent_id = Some(a)).unwrap();
        assert!(
            service
                .update_parents_batch(&[a, b], Some(target), 10, true)
                .is_err()
        );
        assert_eq!(parent_of(b), None);
        service
            .update_parents_batch(&[a, b, a], None, 10, true)
            .unwrap();
        edit_definition(&service, target, |value| value.parent_id = None).unwrap();
        service
            .update_parents_batch(&[a, b, a], Some(target), 10, true)
            .unwrap();
        assert_eq!(parent_of(a), Some(target));
        assert_eq!(parent_of(b), Some(target));
        assert_eq!(service.list_tags().unwrap()[0].children.len(), 2);
        assert!(service.update_parents_batch(&[], None, 10, true).is_err());
        service.soft_delete_tag(b).unwrap();
        assert!(
            service
                .update_parents_batch(&[a, b], None, 10, true)
                .is_err()
        );
        assert_eq!(parent_of(a), Some(target));
        service.update_parents_batch(&[a], None, 10, false).unwrap();
        assert_eq!(parent_of(a), None);
    }

    #[test]
    fn parent_updates_reject_self_and_descendant_cycles() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (root, _) = service.ensure_tag_by_name("root", None, 1).unwrap();
        let (child, _) = service.ensure_tag_by_name("child", Some(root), 1).unwrap();
        let (grandchild, _) = service
            .ensure_tag_by_name("grandchild", Some(child), 1)
            .unwrap();

        assert!(matches!(
            edit_definition(&service, root, |value| value.parent_id = Some(root)),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            edit_definition(&service, root, |value| value.parent_id = Some(grandchild)),
            Err(KError::BadRequest(_))
        ));

        let tree = service.list_tags().unwrap();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].id, root);
        assert_eq!(tree[0].children[0].id, child);
        assert_eq!(tree[0].children[0].children[0].id, grandchild);
    }

    #[test]
    fn parent_updates_reject_missing_deleted_parents_and_deleted_tags() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (tag, _) = service.ensure_tag_by_name("tag", None, 1).unwrap();
        let (parent, _) = service.ensure_tag_by_name("parent", None, 1).unwrap();

        assert!(matches!(
            edit_definition(&service, tag, |value| value.parent_id = Some(i64::MAX)),
            Err(KError::BadRequest(_))
        ));
        service.soft_delete_tag(parent).unwrap();
        assert!(matches!(
            edit_definition(&service, tag, |value| value.parent_id = Some(parent)),
            Err(KError::BadRequest(_))
        ));

        service.soft_delete_tag(tag).unwrap();
        assert!(matches!(
            edit_definition(&service, tag, |value| value.name = "renamed".into()),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            edit_definition(&service, tag, |value| value.parent_id = None),
            Err(KError::BadRequest(_))
        ));
        assert_eq!(service.get_tag_id_by_name("tag").unwrap(), None);
    }

    #[test]
    fn existing_and_reactivated_tags_keep_their_original_parent() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (first_parent, _) = service.ensure_tag_by_name("first-parent", None, 1).unwrap();
        let (second_parent, _) = service
            .ensure_tag_by_name("second-parent", None, 1)
            .unwrap();
        let (tag, _) = service
            .ensure_tag_by_name("child", Some(first_parent), 1)
            .unwrap();

        let (existing, state) = service
            .ensure_tag_by_name("child", Some(second_parent), 2)
            .unwrap();
        assert_eq!(existing, tag);
        assert!(matches!(state, TagUpsert::Existing));
        service.soft_delete_tag(tag).unwrap();
        let (reactivated, state) = service
            .ensure_tag_by_name("child", Some(second_parent), 3)
            .unwrap();
        assert_eq!(reactivated, tag);
        assert!(matches!(state, TagUpsert::Reactivated));

        let tree = service.list_tags().unwrap();
        let first = tree.iter().find(|node| node.id == first_parent).unwrap();
        assert_eq!(first.children.len(), 1);
        assert_eq!(first.children[0].id, tag);
        let second = tree.iter().find(|node| node.id == second_parent).unwrap();
        assert!(second.children.is_empty());
    }

    #[test]
    fn manual_tag_creation_validates_parent_and_reuses_deleted_names() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        assert!(matches!(
            service.insert_tag("orphan", Some(i64::MAX), 1),
            Err(KError::BadRequest(_))
        ));

        service.insert_tag("parent", None, 1).unwrap();
        let parent = service.get_tag_id_by_name("parent").unwrap().unwrap();
        service.insert_tag("child", Some(parent), 1).unwrap();
        let child = service.get_tag_id_by_name("child").unwrap().unwrap();
        assert!(matches!(
            service.insert_tag("child", Some(parent), 2),
            Err(KError::BadRequest(_))
        ));

        service.soft_delete_tag(parent).unwrap();
        assert!(matches!(
            service.insert_tag("blocked", Some(parent), 1),
            Err(KError::BadRequest(_))
        ));

        service.soft_delete_tag(child).unwrap();
        service.insert_tag("child", None, 3).unwrap();
        assert_eq!(service.get_tag_id_by_name("child").unwrap(), Some(child));
        assert_eq!(service.get_tag_creator_by_id(child).unwrap(), 3);
        let tree = service.list_tags().unwrap();
        assert!(tree.iter().any(|node| node.id == child));
    }

    #[test]
    fn renaming_rejects_names_used_by_active_or_deleted_tags() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (first, _) = service.ensure_tag_by_name("first", None, 1).unwrap();
        let (active, _) = service.ensure_tag_by_name("active", None, 1).unwrap();
        let (deleted, _) = service.ensure_tag_by_name("deleted", None, 1).unwrap();

        assert!(matches!(
            edit_definition(&service, first, |value| value.name = "active".into()),
            Err(KError::BadRequest(_))
        ));
        service.soft_delete_tag(deleted).unwrap();
        assert!(matches!(
            edit_definition(&service, first, |value| value.name = "deleted".into()),
            Err(KError::BadRequest(_))
        ));
        assert_eq!(service.get_tag_id_by_name("first").unwrap(), Some(first));
        assert_eq!(service.get_tag_id_by_name("active").unwrap(), Some(active));
    }

    #[test]
    fn mutations_invalidate_the_cached_tree() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (first, _) = service.ensure_tag_by_name("first", None, 1).unwrap();
        assert_eq!(service.list_tags().unwrap().len(), 1);

        let (second, _) = service.ensure_tag_by_name("second", None, 1).unwrap();
        assert_eq!(service.list_tags().unwrap().len(), 2);

        edit_definition(&service, second, |value| value.parent_id = Some(first)).unwrap();
        let tree = service.list_tags().unwrap();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].children.len(), 1);

        service.soft_delete_tag(second).unwrap();
        let tree = service.list_tags().unwrap();
        assert_eq!(tree.len(), 1);
        assert!(tree[0].children.is_empty());
    }

    #[test]
    fn a_tag_with_a_deleted_parent_is_promoted_to_the_root() {
        let database = TestDatabase::new();
        let service = TagService::new(database.pool.clone());
        let (parent, _) = service.ensure_tag_by_name("parent", None, 1).unwrap();
        let (child, _) = service
            .ensure_tag_by_name("child", Some(parent), 1)
            .unwrap();

        service.soft_delete_tag(parent).unwrap();

        let tree = service.list_tags().unwrap();
        assert_eq!(tree.len(), 1);
        assert_eq!(tree[0].id, child);
        assert_eq!(tree[0].parent_id, Some(parent));
    }
}
