use super::item_service::ItemService;
use crate::events::EventPublisher;
use crate::{common::response::KError, db::DbPool};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    sync::{Arc, Mutex},
};
pub const VERSION: i64 = 2;
pub fn bump(c: &Connection) -> rusqlite::Result<usize> {
    c.execute(
        "UPDATE config SET value=value+1 WHERE key='similarity_revision'",
        [],
    )
}
fn revision(c: &Connection) -> rusqlite::Result<i64> {
    c.query_row(
        "SELECT CAST(value AS INTEGER) FROM config WHERE key='similarity_revision'",
        [],
        |r| r.get(0),
    )
}
pub(super) fn check_targets(
    tx: &rusqlite::Transaction<'_>,
    expected: i64,
    ids: &[i64],
) -> Result<(), KError> {
    if revision(tx)? != expected {
        return Err(stale());
    }
    for id in ids {
        if !tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM similarity_items WHERE id=?)",
            [id],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(stale());
        }
    }
    Ok(())
}
fn stale() -> KError {
    KError::Conflict("相似集合已变化，请刷新后重新确认".into())
}
#[derive(Deserialize, Default, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    #[default]
    All,
    Groups,
    Stats,
}
#[derive(Deserialize, Default)]
pub struct Query {
    #[serde(default)]
    pub part: Part,
    pub reference: Option<i64>,
    pub ignored: Option<bool>,
    pub minimum: Option<i64>,
    pub page: Option<usize>,
    pub revision: Option<i64>,
    pub recent: Option<bool>,
}
#[derive(Deserialize)]
pub struct Decision {
    pub action: String,
    pub ids: Vec<i64>,
    pub revision: i64,
    pub minimum: i64,
    pub keep: Option<i64>,
}
#[derive(Clone)]
pub struct Similarity {
    events: EventPublisher,
    db: DbPool,
    cache: Arc<Mutex<Cache>>,
}
#[derive(Default)]
struct Cache {
    revision: i64,
    sets: HashMap<(i64, bool), Arc<Vec<Group>>>,
}
#[derive(Clone, Default)]
struct Group {
    members: BTreeSet<i64>,
    recent: i64,
    score: i64,
}
impl Group {
    fn add(&mut self, id: i64, score: i64, time: i64) {
        self.members.insert(id);
        self.score = self.score.max(score);
        self.recent = self.recent.max(time);
    }
}
// Only allocate nodes for actual matches. Dense indices keep path compression
// and union-by-size independent of the largest item ID in the library.
struct Node {
    parent: usize,
    size: usize,
    score: i64,
    recent: i64,
}
#[derive(Default)]
struct Graph {
    indices: HashMap<i64, usize>,
    nodes: Vec<Node>,
}
impl Graph {
    fn root(nodes: &mut [Node], mut i: usize) -> usize {
        while nodes[i].parent != i {
            let parent = nodes[i].parent;
            nodes[i].parent = nodes[parent].parent;
            i = nodes[i].parent;
        }
        i
    }
    fn add(&mut self, id: i64) -> usize {
        let i = *self.indices.entry(id).or_insert_with(|| {
            let index = self.nodes.len();
            self.nodes.push(Node {
                parent: index,
                size: 1,
                score: 0,
                recent: 0,
            });
            index
        });
        Self::root(&mut self.nodes, i)
    }
    fn join(&mut self, a: i64, b: i64, score: i64, time: i64) {
        let (mut x, mut y) = (self.add(a), self.add(b));
        let nodes = &mut self.nodes;
        if nodes[x].size < nodes[y].size {
            std::mem::swap(&mut x, &mut y);
        }
        if x != y {
            nodes[y].parent = x;
            nodes[x].size += nodes[y].size;
        }
        // Edges inside an existing component can still change both sort keys.
        nodes[x].score = nodes[x].score.max(nodes[y].score).max(score);
        nodes[x].recent = nodes[x].recent.max(nodes[y].recent).max(time);
    }
    fn groups(mut self) -> Vec<Group> {
        let mut sets: HashMap<usize, Group> = HashMap::new();
        for (id, index) in self.indices {
            let root = Self::root(&mut self.nodes, index);
            let node = &self.nodes[root];
            sets.entry(root)
                .or_default()
                .add(id, node.score, node.recent);
        }
        sets.into_values().collect()
    }
}
fn aggregate(c: &Connection, min: i64) -> rusqlite::Result<Vec<Group>> {
    let mut graph = Graph::default();
    let mut stmt = c.prepare(
        "SELECT p.item_id_a,p.item_id_b,p.score,p.discovered_at
         FROM item_similarity_pairs p
         JOIN similarity_items a ON a.id=p.item_id_a
         JOIN similarity_items b ON b.id=p.item_id_b
         WHERE p.algorithm_version=? AND p.ignored_at IS NULL AND p.score>=?",
    )?;
    let mut rows = stmt.query(params![VERSION, min])?;
    while let Some(row) = rows.next()? {
        graph.join(row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?);
    }
    Ok(graph.groups())
}
fn object(c: &Connection, id: i64) -> Result<i64, KError> {
    c.query_row("SELECT id FROM similarity_items WHERE id=?", [id], |r| {
        r.get(0)
    })
    .optional()?
    .ok_or(KError::NotFound("仅支持未分组的活动图片".into()))
}
fn direct(c: &Connection, id: i64, min: i64, ignored: bool) -> Result<Vec<Group>, KError> {
    let key = object(c, id)?;
    let mut hits = BTreeMap::<i64, Group>::new();
    let mut stmt=c.prepare("SELECT i.id,p.score,p.discovered_at FROM (
 SELECT item_id_b AS target,score,discovered_at FROM item_similarity_pairs WHERE item_id_a=?1 AND algorithm_version=?2 AND score>=?3 AND (ignored_at IS NOT NULL)=?4
 UNION ALL SELECT item_id_a,score,discovered_at FROM item_similarity_pairs WHERE item_id_b=?1 AND algorithm_version=?2 AND score>=?3 AND (ignored_at IS NOT NULL)=?4
 ) p JOIN similarity_items i ON i.id=p.target")?;
    let mut rows = stmt.query(params![id, VERSION, min, ignored])?;
    while let Some(r) = rows.next()? {
        let other = r.get(0)?;
        if key == other {
            continue;
        }
        let g = hits.entry(other).or_default();
        g.add(id, r.get(1)?, r.get(2)?);
        g.add(other, r.get(1)?, r.get(2)?);
    }
    Ok(hits.into_values().collect())
}
fn ignored_pairs(c: &Connection, offset: usize) -> rusqlite::Result<(Vec<Group>, usize)> {
    let from = " FROM item_similarity_pairs p JOIN similarity_items a ON a.id=p.item_id_a JOIN similarity_items b ON b.id=p.item_id_b WHERE p.ignored_at IS NOT NULL";
    let total = c.query_row(&format!("SELECT count(*){from}"), [], |r| r.get(0))?;
    let sql = format!(
        "SELECT item_id_a,item_id_b{from} ORDER BY ignored_at DESC,item_id_a,item_id_b LIMIT 20 OFFSET ?"
    );
    let groups = c
        .prepare(&sql)?
        .query_map([offset], |r| {
            let mut g = Group::default();
            for i in 0..2 {
                let id = r.get(i)?;
                g.add(id, 0, 0);
            }
            Ok(g)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok((groups, total))
}
fn minimum(v: i64) -> Result<i64, KError> {
    match v {
        70 | 85 | 95 => Ok(v),
        _ => Err(KError::BadRequest("无效相似等级".into())),
    }
}
impl Similarity {
    pub fn new(db: DbPool) -> Self {
        Self {
            db,
            cache: Default::default(),
            events: EventPublisher::default(),
        }
    }
    pub fn with_events(mut self, events: EventPublisher) -> Self {
        self.events = events;
        self
    }

    fn sets(
        &self,
        c: &Connection,
        rev: i64,
        min: i64,
        recent: bool,
    ) -> Result<Arc<Vec<Group>>, KError> {
        let mut cache = self.cache.lock().map_err(|_| stale())?;
        if rev < cache.revision {
            return Err(stale());
        }
        if rev != cache.revision {
            cache.sets.clear();
            cache.revision = rev
        }
        if let Some(groups) = cache.sets.get(&(min, recent)) {
            return Ok(groups.clone());
        }
        let mut groups = aggregate(c, min)?;
        groups.sort_by_key(|g| {
            (
                if recent { -g.recent } else { -g.score },
                *g.members.iter().next().unwrap(),
            )
        });
        let groups = Arc::new(groups);
        cache.sets.insert((min, recent), groups.clone());
        Ok(groups)
    }
    pub fn list(&self, q: Query) -> Result<Value, KError> {
        let mut conn = self.db.get().map_err(|e| e.to_string())?;
        let c = conn.transaction()?;
        if q.part == Part::Stats {
            return Ok(Value::Object(Self::stats(&c)?));
        }
        let rev = revision(&c)?;
        if q.revision.is_some_and(|r| r != rev) {
            return Err(stale());
        }
        let min = minimum(q.minimum.unwrap_or(70))?;
        let offset = q.page.unwrap_or(1).clamp(1, 10000000) * 20 - 20;
        let ignored = q.ignored.unwrap_or(false);
        let (groups, total) = if let Some(id) = q.reference {
            let mut groups = direct(&c, id, min, ignored)?;
            groups.sort_by_key(|g| -g.score);
            let total = groups.len();
            (groups.into_iter().skip(offset).take(20).collect(), total)
        } else if ignored {
            ignored_pairs(&c, offset)?
        } else {
            let sets = self.sets(&c, rev, min, q.recent.unwrap_or(false))?;
            (
                sets.iter().skip(offset).take(20).cloned().collect(),
                sets.len(),
            )
        };
        let ids = groups
            .iter()
            .flat_map(|g| g.members.iter().copied())
            .collect::<BTreeSet<_>>();
        let mut details = HashMap::new();
        for chunk in ids.into_iter().collect::<Vec<_>>().chunks(400) {
            let sql = format!(
                "SELECT id,width,height,file_type,file_size FROM similarity_items i WHERE id IN ({})",
                vec!["?"; chunk.len()].join(",")
            );
            let mut stmt = c.prepare(&sql)?;
            let mut rows = stmt.query(rusqlite::params_from_iter(chunk))?;
            while let Some(r) = rows.next()? {
                let id = r.get::<_, i64>(0)?;
                let n = |i: usize| r.get::<_, Option<i64>>(i);
                details.insert(id,json!({"id":id,"width":n(1)?,"height":n(2)?,"format":n(3)?,"bytes":n(4)?,"cover":null,"count":0}));
            }
        }
        let result = groups
            .iter()
            .map(|g| {
                let items = g.members.iter().map(|id| &details[id]).collect::<Vec<_>>();
                json!({"score":g.score,"items":items})
            })
            .collect::<Vec<_>>();
        let mut response = json!({"groups":result,"total":total,"revision":rev});
        if q.part == Part::All {
            response.as_object_mut().unwrap().extend(Self::stats(&c)?);
        }
        Ok(response)
    }
    fn stats(c: &Connection) -> Result<serde_json::Map<String, Value>, KError> {
        let (stats,waiting,failed) = c.query_row(
            "SELECT count(*),count(f.fingerprint),count(CASE WHEN f.fingerprint IS NULL AND f.attempts>0 THEN 1 END),
            count(CASE WHEN f.fingerprint IS NULL AND f.attempts=0 AND f.retry_at>0 THEN 1 END),
            count(CASE WHEN f.fingerprint IS NULL AND f.attempts=0 AND f.retry_at>0 AND i.id IN (SELECT item_id FROM similarity_snapshot_failures) THEN 1 END)
         FROM similarity_items i LEFT JOIN item_fingerprints f ON i.id=f.item_id AND f.algorithm_version=?
         ",
            [VERSION],
            |r| Ok(([r.get::<_, i64>(0)?, r.get(1)?, r.get(2)?],r.get::<_,i64>(3)?,r.get::<_,i64>(4)?)),
        )?;
        Ok(serde_json::Map::from_iter([
            ("stats".into(), json!(stats)),
            ("waiting_snapshots".into(), json!(waiting - failed)),
            ("failed_snapshots".into(), json!(failed)),
        ]))
    }
    pub fn decide(&self, d: Decision, actor: i32) -> Result<(), KError> {
        let mut conn = self.db.get().map_err(|e| e.to_string())?;
        let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
        if revision(&tx)? != d.revision {
            return Err(stale());
        }
        let min = minimum(d.minimum)?;
        let ids = d.ids.iter().copied().collect::<BTreeSet<_>>();
        if ids.len() < 2 || ids.len() != d.ids.len() {
            return Err(stale());
        }
        // Older clients send "keep". New clients must never fall back to
        // deletion-only behavior when talking to an older server.
        let merge_set = matches!(d.action.as_str(), "merge_set" | "keep");
        match d.action.as_str() {
            "restore" | "ignore_pair" if ids.len() == 2 => {
                let a = *ids.first().unwrap();
                let b = *ids.last().unwrap();
                object(&tx, a)?;
                object(&tx, b)?;
                let changed = if d.action == "restore" {
                    tx.execute("UPDATE item_similarity_pairs SET ignored_at=NULL,ignored_by=NULL WHERE item_id_a=? AND item_id_b=? AND ignored_at IS NOT NULL",params![a,b])?
                } else {
                    tx.execute("UPDATE item_similarity_pairs SET ignored_at=unixepoch(),ignored_by=? WHERE item_id_a=? AND item_id_b=? AND ignored_at IS NULL AND algorithm_version=? AND score>=?",params![actor,a,b,VERSION,min])?
                };
                if changed == 0 {
                    return Err(stale());
                }
            }
            "assign" => {
                let cover = d.keep.filter(|id| ids.contains(id)).ok_or_else(stale)?;
                for &id in &d.ids {
                    if id != cover {
                        ItemService::assign_diff_cover_tx(&tx, id, cover)?;
                    }
                }
            }
            "ignore" | "keep" | "merge_set" => {
                let sets = self.sets(&tx, d.revision, min, false)?;
                if !sets.iter().any(|g| g.members.iter().eq(ids.iter())) {
                    return Err(stale());
                }
                if merge_set {
                    let keep = d.keep.filter(|id| ids.contains(id)).ok_or_else(stale)?;
                    check_targets(&tx, d.revision, &d.ids)?;
                    ItemService::merge_images_tx(&tx, keep, &ids, actor, &self.events)?;
                } else {
                    // All active edges incident to a component end within that component.
                    tx.execute("UPDATE item_similarity_pairs SET ignored_at=unixepoch(),ignored_by=?1 WHERE (item_id_a,item_id_b) IN (
SELECT p.item_id_a,p.item_id_b FROM item_similarity_pairs p JOIN similarity_items a ON a.id=p.item_id_a JOIN similarity_items b ON b.id=p.item_id_b
WHERE p.algorithm_version=?2 AND p.score>=?3 AND p.ignored_at IS NULL
AND a.id IN (SELECT value FROM json_each(?4)))",params![actor,VERSION,min,serde_json::to_string(&ids)?])?;
                }
            }
            _ => return Err(KError::BadRequest("无效操作".into())),
        }
        bump(&tx)?;
        tx.commit()?;
        if merge_set {
            self.events.wake();
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{common::file_type::FileType, test_support::TestDatabase};
    fn fixture() -> (TestDatabase, Similarity, ItemService, Vec<i64>) {
        let db = TestDatabase::new();
        let ids: Vec<_> = ["a", "b", "c"]
            .map(|n| db.insert_item(n, FileType::PNG))
            .into();
        for w in ids.windows(2) {
            db.pool
                .get()
                .unwrap()
                .execute(
                    "INSERT INTO item_similarity_pairs VALUES(?,?,?,90,1,NULL,NULL)",
                    params![w[0], w[1], VERSION],
                )
                .unwrap();
        }
        let sim = Similarity::new(db.pool.clone());
        let items = ItemService::new(db.pool.clone(), db.config());
        (db, sim, items, ids)
    }
    fn decide(s: &Similarity, action: &str, ids: &[i64]) -> Result<(), KError> {
        s.decide(
            Decision {
                action: action.into(),
                ids: ids.to_vec(),
                minimum: 70,
                revision: revision(&s.db.get().unwrap()).unwrap(),
                keep: Some(ids[0]),
            },
            1,
        )
    }
    #[test]
    fn unsupported_formats_are_excluded_from_progress_and_analysis() {
        let (db, service, _, _) = fixture();
        for (name, kind) in [
            ("avif", FileType::AVIF),
            ("heic", FileType::HEIC),
            ("gif", FileType::GIF),
        ] {
            let id = db.insert_item(name, kind);
            assert!(matches!(
                object(&db.pool.get().unwrap(), id),
                Err(KError::NotFound(_))
            ));
        }
        assert_eq!(
            service.list(Query::default()).unwrap()["stats"],
            json!([3, 0, 0])
        );
    }
    #[test]
    fn stale_or_grouped_targets_cannot_be_deleted_or_merged() {
        let (db, _, items, ids) = fixture();
        let rev = || revision(&db.pool.get().unwrap()).unwrap();
        let old = rev();
        items.create_diff_group(ids[0], &ids[..2]).unwrap();
        assert_ne!(old, rev());
        for version in [old, rev()] {
            assert!(matches!(
                items.soft_delete_checked(ids[0], Some(1), Some(version)),
                Err(KError::Conflict(_))
            ));
            assert!(matches!(
                items.merge_images(ids[2], &ids, 1, Some(version)),
                Err(KError::Conflict(_))
            ));
        }
        assert!(matches!(
            items.soft_delete_checked(ids[2], Some(1), Some(old)),
            Err(KError::Conflict(_))
        ));
        assert_eq!(items.list_item_ids().unwrap().len(), 3);
        items.dissolve_diff_group_by_item(ids[0]).unwrap();
        items
            .merge_images(ids[2], &ids[1..], 1, Some(rev()))
            .unwrap();
        items
            .soft_delete_checked(ids[0], Some(1), Some(rev()))
            .unwrap();
    }
    #[test]
    fn chain_excludes_grouped_items_and_restores() {
        let (_db, s, items, ids) = fixture();
        let list = || s.list(Query::default()).unwrap();
        assert_eq!(list()["groups"][0]["items"].as_array().unwrap().len(), 3);
        assert_eq!(
            s.list(Query {
                reference: Some(ids[0]),
                ..Default::default()
            })
            .unwrap()["total"],
            1
        );
        assert_eq!(
            s.list(Query {
                reference: Some(ids[1]),
                ..Default::default()
            })
            .unwrap()["total"],
            2
        );
        items.soft_delete_item(ids[1], Some(1)).unwrap();
        assert_eq!(list()["total"], 0);
        items.restore_item(ids[1]).unwrap();
        assert_eq!(list()["total"], 1);
        items.create_diff_group(ids[0], &ids[..2]).unwrap();
        assert_eq!(list()["total"], 0);
        assert_eq!(list()["stats"][0], 1);
        for &id in &ids[..2] {
            assert!(
                s.list(Query {
                    reference: Some(id),
                    ..Default::default()
                })
                .is_err()
            );
        }
        assert_eq!(
            s.list(Query {
                reference: Some(ids[2]),
                ..Default::default()
            })
            .unwrap()["total"],
            0
        );
        assert!(decide(&s, "ignore", &[ids[0], ids[2]]).is_err());
        items.dissolve_diff_group_by_item(ids[0]).unwrap();
        decide(&s, "ignore_pair", &ids[1..]).unwrap();
        assert_eq!(list()["total"], 1);
        assert_eq!(
            s.list(Query {
                ignored: Some(true),
                ..Default::default()
            })
            .unwrap()["total"],
            1
        );
        decide(&s, "restore", &ids[1..]).unwrap();
        assert_eq!(list()["groups"][0]["items"].as_array().unwrap().len(), 3);
    }
    #[test]
    fn assign_is_atomic_and_purge_removes_both_directions() {
        let (db, s, items, ids) = fixture();
        let extra = db.insert_item("extra", FileType::PNG);
        items.create_diff_group(ids[0], &[ids[0], extra]).unwrap();
        assert!(decide(&s, "assign", &[ids[0], ids[1], extra]).is_err());
        assert_eq!(db.diff_cover_id(ids[1]), None);
        decide(&s, "assign", &ids).unwrap();
        assert_eq!(s.list(Query::default()).unwrap()["total"], 0);
        items.dissolve_diff_group_by_item(ids[0]).unwrap();
        items.soft_delete_item(ids[1], Some(1)).unwrap();
        items.purge_item(ids[1]).unwrap();
        assert_eq!(
            db.pool
                .get()
                .unwrap()
                .query_row("SELECT count(*) FROM item_similarity_pairs", [], |r| r
                    .get::<_, usize>(0))
                .unwrap(),
            0
        );
    }
    #[test]
    fn keep_merges_links_and_tags_and_rolls_back_on_failure() {
        let (db, s, items, ids) = fixture();
        let shared = db.insert_tag("shared");
        let extra = db.insert_tag("extra");
        db.bind_tag(ids[0], shared);
        db.bind_tag(ids[1], shared);
        db.bind_tag(ids[2], extra);
        let conn = db.pool.get().unwrap();
        for (id, url) in ids.iter().zip(["a", "b", "a"]) {
            conn.execute(
                "UPDATE items SET source_url=? WHERE id=?",
                params![
                    json!([{"url":format!("https://example.org/{url}")}]).to_string(),
                    id
                ],
            )
            .unwrap();
        }
        let before = revision(&conn).unwrap();
        conn.execute_batch("CREATE TRIGGER fail_keep BEFORE UPDATE OF source_url ON items BEGIN SELECT RAISE(ABORT, 'rollback'); END;").unwrap();
        let targets = [ids[1], ids[0], ids[2]];
        assert!(decide(&s, "merge_set", &targets).is_err());
        assert_eq!(revision(&conn).unwrap(), before);
        assert_eq!(db.item_tag_ids(ids[1]), vec![shared]);
        assert!(ids.iter().all(|id| items.get_item_by_id(*id).is_ok()));
        conn.execute_batch("DROP TRIGGER fail_keep").unwrap();
        decide(&s, "merge_set", &targets).unwrap();
        assert_eq!(db.item_tag_ids(ids[1]), vec![shared, extra]);
        let kept = items.get_item_by_id(ids[1]).unwrap();
        assert_eq!(
            kept.source_url
                .iter()
                .map(|u| u.url.as_str())
                .collect::<Vec<_>>(),
            vec!["https://example.org/b", "https://example.org/a"]
        );
        assert!(items.get_item_by_id(ids[0]).is_err());
        assert!(items.get_item_by_id(ids[2]).is_err());
    }

    #[test]
    fn keep_checks_scope_and_revision() {
        let (db, s, _items, ids) = fixture();
        assert!(decide(&s, "keep", &ids[..2]).is_err());
        decide(&s, "ignore_pair", &ids[..2]).unwrap();
        assert!(
            s.decide(
                Decision {
                    action: "keep".into(),
                    ids: ids.clone(),
                    minimum: 70,
                    revision: 0,
                    keep: Some(ids[0])
                },
                1
            )
            .is_err()
        );
        decide(&s, "restore", &ids[..2]).unwrap();
        decide(&s, "keep", &ids).unwrap();
        assert_eq!(
            db.pool
                .get()
                .unwrap()
                .query_row(
                    "SELECT count(*) FROM items WHERE deleted_at IS NOT NULL",
                    [],
                    |r| r.get::<_, usize>(0)
                )
                .unwrap(),
            2
        );
    }

    #[test]
    fn split_reads_match_legacy_response_and_skip_unneeded_tables() {
        let (db, service, _, _) = fixture();
        let full = service.list(Query::default()).unwrap();
        let conn = db.pool.get().unwrap();
        conn.execute_batch("DROP TABLE item_similarity_pairs")
            .unwrap();
        let stats = service
            .list(Query {
                part: Part::Stats,
                ..Default::default()
            })
            .unwrap();
        assert_eq!(stats["stats"], full["stats"]);
        assert!(stats.get("groups").is_none());
        conn.execute_batch("DROP TABLE item_fingerprints").unwrap();
        let groups = service
            .list(Query {
                part: Part::Groups,
                ..Default::default()
            })
            .unwrap();
        assert!(groups.get("stats").is_none());
        let mut combined = groups;
        combined
            .as_object_mut()
            .unwrap()
            .extend(stats.as_object().unwrap().clone());
        assert_eq!(combined, full);
    }

    #[test]
    fn connected_components_keep_extremes_after_merges_and_cycles() {
        let mut graph = Graph::default();
        graph.join(1, 2, 70, 55);
        graph.join(3, i64::MAX, 95, 20);
        graph.join(3, 1, 85, 15);
        graph.join(2, 3, 99, 10);
        let groups = graph.groups();
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].members.len(), 4);
        assert_eq!((groups[0].score, groups[0].recent), (99, 55));
    }

    #[test]
    #[ignore = "manual synthetic scale check"]
    fn synthetic_scale() {
        for (size, paired) in [(40000, 1000), (40000, 40000), (90000, 90000)] {
            let db = TestDatabase::new();
            let conn = db.pool.get().unwrap();
            conn.execute_batch(&format!("BEGIN;
WITH RECURSIVE seq(n) AS (VALUES(1) UNION ALL SELECT n+1 FROM seq WHERE n<{size})
INSERT INTO items(id,name,file_type,file_path,file_size,creator) SELECT n,'sample',2,'synthetic',1,1 FROM seq;
INSERT INTO item_fingerprints SELECT id,{VERSION},zeroblob(308),0,0 FROM items;
INSERT INTO item_similarity_pairs SELECT i.id,i.id+d,{VERSION},91,1,NULL,NULL FROM items i CROSS JOIN (SELECT 1 d UNION ALL SELECT 2 UNION ALL SELECT 3) WHERE i.id<={paired} AND (i.id-1)%10+d<10;
COMMIT;")).unwrap();
            let service = Similarity::new(db.pool.clone());
            let start = std::time::Instant::now();
            let res = service
                .list(Query {
                    part: Part::Groups,
                    ..Default::default()
                })
                .unwrap();
            let cold = start.elapsed();
            assert_eq!(res["total"], paired / 10);
            let start = std::time::Instant::now();
            let page = service
                .list(Query {
                    part: Part::Groups,
                    page: Some(2),
                    ..Default::default()
                })
                .unwrap();
            eprintln!(
                "{size} items ({paired} paired): cold {cold:?}, next page {:?}",
                start.elapsed()
            );
            assert_eq!(page["groups"].as_array().unwrap().len(), 20);
            for column in ["item_id_a", "item_id_b"] {
                let plan:String=conn.query_row(&format!("EXPLAIN QUERY PLAN SELECT score FROM item_similarity_pairs WHERE {column}=1 AND ignored_at IS NULL"),[],|r|r.get(3)).unwrap();
                assert!(plan.contains("SEARCH"), "{plan}");
            }
        }
    }
}
