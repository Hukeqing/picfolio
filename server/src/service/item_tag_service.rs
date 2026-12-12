use crate::common::response::KError;
use crate::db::DbPool;
use crate::events::{EventPublisher, changes::TagChanges};
use crate::service::common::{common_select, common_select_all};
use crate::service::tag_service::Tag;
use chrono::Utc;
use rusqlite::{OptionalExtension, Transaction, TransactionBehavior, params};
use std::collections::HashSet;
use uuid::Uuid;

#[derive(Clone)]
pub struct ItemTagService {
    db: DbPool,
    events: EventPublisher,
}

impl ItemTagService {
    pub fn new(db: DbPool) -> Self {
        Self {
            db,
            events: EventPublisher::default(),
        }
    }

    pub fn with_events(mut self, events: EventPublisher) -> Self {
        self.events = events;
        self
    }

    fn get_related_item_ids_tx(tx: &Transaction<'_>, item_id: i64) -> Result<Vec<i64>, KError> {
        let diff_cover_id: Option<i64> = tx
            .query_row(
                "SELECT diff_cover_id FROM items WHERE id = ?1 AND deleted_at IS NULL",
                params![item_id],
                |row| row.get(0),
            )
            .map_err(|_| KError::BadRequest("Item not found".into()))?;

        let Some(diff_cover_id) = diff_cover_id else {
            return Ok(vec![item_id]);
        };

        let mut stmt = tx
            .prepare(
                "SELECT id FROM items WHERE diff_cover_id = ?1 AND deleted_at IS NULL ORDER BY created_at DESC, id DESC",
            )
            .map_err(|e| KError::InternalServerError(format!("Error prepare sql: {}", e)))?;
        let mut item_ids = stmt
            .query_map(params![diff_cover_id], |row| row.get::<_, i64>(0))
            .map_err(|e| KError::InternalServerError(format!("Error querying: {}", e)))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| KError::InternalServerError(format!("Error mapping row: {}", e)))?;

        if diff_cover_id == item_id && !item_ids.contains(&item_id) {
            item_ids.push(item_id);
        }
        item_ids.sort_unstable();
        item_ids.dedup();
        Ok(item_ids)
    }

    fn bind_tag_for_item_tx(
        tx: &Transaction<'_>,
        item_id: i64,
        tag_id: i64,
        creator: i32,
        now_ts: i64,
    ) -> Result<bool, KError> {
        let relation_exists: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM item_tags WHERE item_id = ?1 AND tag_id = ?2",
                params![item_id, tag_id],
                |row| row.get(0),
            )
            .map_err(|e| KError::InternalServerError(format!("Error querying: {}", e)))?;
        if relation_exists > 0 {
            return Ok(false);
        }

        tx.execute(
            "INSERT INTO item_tags (item_id, tag_id, creator, created_at) VALUES (?1, ?2, ?3, ?4)",
            params![item_id, tag_id, creator, now_ts],
        )
        .map_err(|e| KError::InternalServerError(format!("Insert item tag error: {}", e)))?;
        Ok(true)
    }

    fn unbind_tag_for_item_tx(
        tx: &Transaction<'_>,
        item_id: i64,
        tag_id: i64,
        required_creator: Option<i32>,
    ) -> Result<bool, KError> {
        let binding_creator: Option<i32> = tx
            .query_row(
                "SELECT creator FROM item_tags WHERE item_id = ?1 AND tag_id = ?2",
                params![item_id, tag_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(|e| KError::InternalServerError(format!("Error querying: {}", e)))?;
        let Some(binding_creator) = binding_creator else {
            return Ok(false);
        };
        if required_creator.is_some_and(|creator| creator != binding_creator) {
            return Err(KError::Forbidden);
        }

        tx.execute(
            "DELETE FROM item_tags WHERE item_id = ?1 AND tag_id = ?2",
            params![item_id, tag_id],
        )
        .map_err(|e| KError::InternalServerError(format!("Delete item tag error: {}", e)))?;
        Ok(true)
    }

    fn list_active_tag_ids_tx(tx: &Transaction<'_>, item_id: i64) -> Result<Vec<i64>, KError> {
        let exists: bool = tx
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM items WHERE id = ?1 AND deleted_at IS NULL)",
                [item_id],
                |row| row.get(0),
            )
            .map_err(|e| KError::InternalServerError(format!("Validate item error: {e}")))?;
        if !exists {
            return Err(KError::BadRequest("Item not found".into()));
        }
        let mut statement = tx
            .prepare(
                "SELECT t.id FROM item_tags it JOIN tags t ON t.id = it.tag_id \
                 WHERE it.item_id = ?1 AND t.is_delete = 0 ORDER BY t.id",
            )
            .map_err(|e| KError::InternalServerError(format!("Prepare item tags error: {e}")))?;
        statement
            .query_map([item_id], |row| row.get(0))
            .map_err(|e| KError::InternalServerError(format!("Query item tags error: {e}")))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| KError::InternalServerError(format!("Read item tags error: {e}")))
    }

    fn validate_item_and_tag_tx(
        tx: &Transaction<'_>,
        item_id: i64,
        tag_id: i64,
    ) -> Result<(), KError> {
        let item_exists: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM items WHERE id = ?1 AND deleted_at IS NULL",
                params![item_id],
                |row| row.get(0),
            )
            .map_err(|e| KError::InternalServerError(format!("Error querying: {}", e)))?;
        if item_exists == 0 {
            return Err(KError::BadRequest("Item not found".into()));
        }

        let tag_exists: i64 = tx
            .query_row(
                "SELECT COUNT(*) FROM tags WHERE id = ?1 AND is_delete = 0",
                params![tag_id],
                |row| row.get(0),
            )
            .map_err(|e| KError::InternalServerError(format!("Error querying: {}", e)))?;
        if tag_exists == 0 {
            return Err(KError::BadRequest("Tag not found or deleted".into()));
        }
        Ok(())
    }

    pub fn bind_tag(&self, item_id: i64, tag_id: i64, creator: i32) -> Result<(), KError> {
        let mut db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {}", e)))?;

        Self::validate_item_and_tag_tx(&tx, item_id, tag_id)?;
        let related_item_ids = Self::get_related_item_ids_tx(&tx, item_id)?;
        let mut changes = TagChanges::new(&self.events);
        let now_ts = Utc::now().timestamp();
        for related_item_id in related_item_ids {
            let changed =
                Self::bind_tag_for_item_tx(&tx, related_item_id, tag_id, creator, now_ts)?;
            changes.record(related_item_id, changed);
        }

        changes.record_tx(&tx, &self.events, Uuid::new_v4(), creator)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {}", e)))?;
        self.events.wake();
        Ok(())
    }

    pub fn sync_tags_for_items(
        &self,
        item_ids: &[i64],
        final_tag_ids: &[i64],
        creator: i32,
        can_remove_others: bool,
    ) -> Result<(), KError> {
        if item_ids.is_empty() {
            return Err(KError::BadRequest("item_ids is required".into()));
        }
        let mut unique_item_ids = item_ids.to_vec();
        unique_item_ids.sort_unstable();
        unique_item_ids.dedup();

        let mut unique_final_tag_ids = final_tag_ids.to_vec();
        unique_final_tag_ids.sort_unstable();
        unique_final_tag_ids.dedup();

        let mut db = self
            .db
            .get()
            .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;
        let tx = db
            .transaction_with_behavior(TransactionBehavior::Immediate)
            .map_err(|e| KError::InternalServerError(format!("Begin transaction error: {}", e)))?;

        let mut changes = TagChanges::new(&self.events);
        let mut common_tag_ids: Option<Vec<i64>> = None;
        for item_id in &unique_item_ids {
            let current_tag_ids = Self::list_active_tag_ids_tx(&tx, *item_id)?;
            common_tag_ids = Some(match common_tag_ids.take() {
                Some(existing) => existing
                    .into_iter()
                    .filter(|tag_id| current_tag_ids.contains(tag_id))
                    .collect(),
                None => current_tag_ids,
            });
        }

        let common_tag_ids = common_tag_ids.unwrap_or_default();
        let now_ts = Utc::now().timestamp();
        let required_creator = (!can_remove_others).then_some(creator);
        let mut processed_related_item_ids = HashSet::new();
        for item_id in unique_item_ids {
            let related_item_ids = Self::get_related_item_ids_tx(&tx, item_id)?;
            if related_item_ids
                .iter()
                .all(|related_item_id| processed_related_item_ids.contains(related_item_id))
            {
                continue;
            }
            processed_related_item_ids.extend(related_item_ids.iter().copied());

            for tag_id in &unique_final_tag_ids {
                Self::validate_item_and_tag_tx(&tx, item_id, *tag_id)?;
                if common_tag_ids.contains(tag_id) {
                    continue;
                }
                for related_item_id in &related_item_ids {
                    let changed = Self::bind_tag_for_item_tx(
                        &tx,
                        *related_item_id,
                        *tag_id,
                        creator,
                        now_ts,
                    )?;
                    changes.record(*related_item_id, changed);
                }
            }

            for tag_id in &common_tag_ids {
                Self::validate_item_and_tag_tx(&tx, item_id, *tag_id)?;
                if unique_final_tag_ids.contains(tag_id) {
                    continue;
                }
                let mut deleted_any = false;
                for related_item_id in &related_item_ids {
                    let changed = Self::unbind_tag_for_item_tx(
                        &tx,
                        *related_item_id,
                        *tag_id,
                        required_creator,
                    )?;
                    deleted_any |= changed;
                    changes.record(*related_item_id, changed);
                }
                if !deleted_any {
                    return Err(KError::BadRequest("Item-tag relation not found".into()));
                }
            }
        }

        changes.record_tx(&tx, &self.events, Uuid::new_v4(), creator)?;
        tx.commit()
            .map_err(|e| KError::InternalServerError(format!("Commit transaction error: {}", e)))?;
        self.events.wake();
        Ok(())
    }

    pub fn list_tags_by_item_with_creator(&self, item_id: i64) -> Result<Vec<(Tag, i32)>, KError> {
        let item_exists: i64 = common_select(
            self.db.clone(),
            "SELECT COUNT(*) FROM items WHERE id = ?1 AND deleted_at IS NULL",
            [item_id],
            |row| row.get(0),
        )?;
        if item_exists == 0 {
            return Err(KError::BadRequest("Item not found".into()));
        }

        common_select_all(
            self.db.clone(),
            r#"
            SELECT
                t.id, t.name, t.parent_id, t.creator, t.is_delete, t.created_at, t.updated_at,
                it.creator, t.aliases
            FROM tags t
            INNER JOIN item_tags it ON it.tag_id = t.id
            WHERE it.item_id = ?1 AND t.is_delete = 0
            ORDER BY t.created_at DESC
            "#,
            [item_id],
            |row| {
                let tag = Tag::from(row)?;
                let binding_creator = row.get(7)?;
                Ok((tag, binding_creator))
            },
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::file_type::FileType;
    use crate::service::item_service::ItemService;
    use crate::test_support::TestDatabase;

    #[test]
    fn sync_replaces_common_tags_without_removing_partial_tags() {
        let database = TestDatabase::new();
        let service = ItemTagService::new(database.pool.clone());
        let first = database.insert_item("first", FileType::PNG);
        let second = database.insert_item("second", FileType::PNG);
        let common = database.insert_tag("common");
        let partial = database.insert_tag("partial");
        let replacement = database.insert_tag("replacement");
        database.bind_tag(first, common);
        database.bind_tag(second, common);
        database.bind_tag(first, partial);

        service
            .sync_tags_for_items(&[first, second], &[replacement], 7, true)
            .unwrap();

        assert_eq!(database.item_tag_ids(first), vec![partial, replacement]);
        assert_eq!(database.item_tag_ids(second), vec![replacement]);
    }

    #[test]
    fn sync_from_a_diff_member_updates_the_whole_group() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let tag_service = ItemTagService::new(database.pool.clone());
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::JPEG);
        let tag = database.insert_tag("group-tag");
        item_service
            .create_diff_group(cover, &[cover, member])
            .unwrap();

        tag_service
            .sync_tags_for_items(&[member], &[tag], 8, true)
            .unwrap();

        assert_eq!(database.item_tag_ids(cover), vec![tag]);
        assert_eq!(database.item_tag_ids(member), vec![tag]);
    }

    #[test]
    fn invalid_tag_rolls_back_all_changes() {
        let database = TestDatabase::new();
        let service = ItemTagService::new(database.pool.clone());
        let item = database.insert_item("item", FileType::PNG);
        let existing = database.insert_tag("existing");
        let valid_new = database.insert_tag("valid-new");
        database.bind_tag(item, existing);

        let error = service
            .sync_tags_for_items(&[item], &[valid_new, i64::MAX], 9, true)
            .unwrap_err();

        assert!(matches!(error, KError::BadRequest(_)));
        assert_eq!(database.item_tag_ids(item), vec![existing]);
    }

    #[test]
    fn sync_rejects_an_empty_item_list() {
        let database = TestDatabase::new();
        let service = ItemTagService::new(database.pool.clone());
        let tag = database.insert_tag("tag");

        assert!(matches!(
            service.sync_tags_for_items(&[], &[tag], 1, true),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn sync_deduplicates_repeated_item_and_tag_ids() {
        let database = TestDatabase::new();
        let service = ItemTagService::new(database.pool.clone());
        let item = database.insert_item("item", FileType::PNG);
        let tag = database.insert_tag("tag");

        service
            .sync_tags_for_items(&[item, item], &[tag, tag], 5, true)
            .unwrap();

        assert_eq!(database.item_tag_ids(item), vec![tag]);
        let bindings = service.list_tags_by_item_with_creator(item).unwrap();
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].1, 5);
    }

    #[test]
    fn sync_accepts_an_empty_final_set_to_remove_all_common_tags() {
        let database = TestDatabase::new();
        let service = ItemTagService::new(database.pool.clone());
        let first = database.insert_item("first", FileType::PNG);
        let second = database.insert_item("second", FileType::JPEG);
        let common = database.insert_tag("common");
        let first_only = database.insert_tag("first-only");
        database.bind_tag(first, common);
        database.bind_tag(second, common);
        database.bind_tag(first, first_only);

        service
            .sync_tags_for_items(&[first, second], &[], 5, true)
            .unwrap();

        assert_eq!(database.item_tag_ids(first), vec![first_only]);
        assert!(database.item_tag_ids(second).is_empty());
    }

    #[test]
    fn deleted_tags_are_rejected_without_partial_changes() {
        let database = TestDatabase::new();
        let service = ItemTagService::new(database.pool.clone());
        let tag_service = crate::service::tag_service::TagService::new(database.pool.clone());
        let item = database.insert_item("item", FileType::PNG);
        let existing = database.insert_tag("existing");
        let deleted = database.insert_tag("deleted");
        database.bind_tag(item, existing);
        tag_service.soft_delete_tag(deleted).unwrap();

        assert!(matches!(
            service.sync_tags_for_items(&[item], &[deleted], 6, true),
            Err(KError::BadRequest(_))
        ));
        assert_eq!(database.item_tag_ids(item), vec![existing]);
        assert!(matches!(
            service.bind_tag(item, deleted, 6),
            Err(KError::BadRequest(_))
        ));
    }

    #[test]
    fn selecting_multiple_members_of_one_diff_group_updates_it_once() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let service = ItemTagService::new(database.pool.clone());
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::JPEG);
        let old = database.insert_tag("old");
        let replacement = database.insert_tag("replacement");
        item_service
            .create_diff_group(cover, &[cover, member])
            .unwrap();
        service.bind_tag(cover, old, 1).unwrap();

        service
            .sync_tags_for_items(&[cover, member], &[replacement], 7, true)
            .unwrap();

        assert_eq!(database.item_tag_ids(cover), vec![replacement]);
        assert_eq!(database.item_tag_ids(member), vec![replacement]);
    }

    #[test]
    fn tag_queries_and_binding_reject_missing_items() {
        let database = TestDatabase::new();
        let service = ItemTagService::new(database.pool.clone());
        let tag = database.insert_tag("tag");

        assert!(matches!(
            service.list_tags_by_item_with_creator(i64::MAX),
            Err(KError::BadRequest(_))
        ));
        assert!(matches!(
            service.bind_tag(i64::MAX, tag, 1),
            Err(KError::BadRequest(_))
        ));
    }
}
