//! Collect only IDs whose SQL mutation actually changed rows; no snapshot queries.
use super::{EventKind, EventPayload, EventPublisher, MAX_ITEMS};
use std::collections::BTreeSet;
use uuid::Uuid;

pub struct TagChanges {
    ids: Option<BTreeSet<i64>>,
}
impl TagChanges {
    pub fn new(publisher: &EventPublisher) -> Self {
        Self {
            ids: publisher
                .has_subscribers(EventKind::ItemTagsChanged)
                .then(BTreeSet::new),
        }
    }
    pub fn record(&mut self, id: i64, changed: bool) {
        if changed {
            if let Some(ids) = &mut self.ids {
                ids.insert(id);
            }
        }
    }
    pub fn record_tx(
        self,
        conn: &rusqlite::Connection,
        publisher: &EventPublisher,
        operation: Uuid,
        actor: i32,
    ) -> Result<(), crate::common::response::KError> {
        if let Some(ids) = self.ids {
            let ids: Vec<_> = ids.into_iter().collect();
            for chunk in ids.chunks(MAX_ITEMS) {
                publisher.record_tx(
                    conn,
                    operation,
                    actor,
                    EventPayload::ItemTagsChanged(chunk.to_vec()),
                )?;
            }
        }
        Ok(())
    }
}
