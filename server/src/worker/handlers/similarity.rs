use crate::{
    common::response::KError,
    db::DbPool,
    service::{
        item_service::ItemService,
        job_service::JobService,
        similarity::{VERSION, bump},
    },
    worker::{JobContext, JobHandler, JobStep},
};
use chrono::Utc;
use image::{DynamicImage, imageops::FilterType};
use rusqlite::{TransactionBehavior, params};
use std::sync::LazyLock;

pub struct Analysis {
    pub db: DbPool,
    pub items: ItemService,
    pub jobs: JobService,
}

// Low-frequency DCT sign bits, horizontal gradients and a tiny luminance plane.
struct Fingerprint {
    bits: [u64; 6],
    pixels: [u8; 256],
    color: [u8; 3],
    contrast: u8,
}
impl Fingerprint {
    fn image(image: DynamicImage) -> Self {
        let mut rgb = image.resize_exact(32, 32, FilterType::Triangle).to_rgba8();
        for p in rgb.pixels_mut() {
            let alpha = p[3] as u16;
            for v in &mut p.0[..3] {
                *v = 255 - (((255 - *v as u16) * alpha) / 255) as u8;
            }
            p[3] = 255;
        }
        let color = std::array::from_fn(|i| {
            (rgb.pixels().map(|p| u32::from(p[i])).sum::<u32>() / 1024) as u8
        });
        let gray = DynamicImage::ImageRgba8(rgb).into_luma8();
        let pixels: [u8; 256] = image::imageops::resize(&gray, 16, 16, FilterType::Triangle)
            .into_raw()
            .try_into()
            .unwrap();
        let mean = pixels.iter().map(|&v| v as f32).sum::<f32>() / 256.;
        let variance = pixels
            .iter()
            .map(|&v| (v as f32 - mean).powi(2))
            .sum::<f32>()
            / 256.;
        let contrast = variance.sqrt() as u8;
        static BASIS: LazyLock<[[f32; 32]; 16]> = LazyLock::new(|| {
            std::array::from_fn(|k| {
                std::array::from_fn(|x| {
                    ((x as f32 + 0.5) * k as f32 * std::f32::consts::PI / 32.).cos()
                })
            })
        });
        let mut rows = [[0f32; 16]; 32];
        for (row, src) in rows.iter_mut().zip(gray.as_raw().chunks_exact(32)) {
            for (out, basis) in row.iter_mut().zip(BASIS.iter()) {
                *out = src.iter().zip(basis).map(|(&v, b)| v as f32 * b).sum();
            }
        }
        let mut bits = [0u64; 6];
        for (y, basis) in BASIS.iter().enumerate() {
            for x in 0..16 {
                let i = y * 16 + x;
                if rows.iter().zip(basis).map(|(r, b)| r[x] * b).sum::<f32>() > 1. {
                    bits[i / 64] |= 1 << (i % 64);
                }
            }
        }
        for i in 0..128 {
            let x = i / 8 * 16 + i % 8 * 2;
            if pixels[x] > pixels[x + 1] {
                bits[4 + i / 64] |= 1 << (i % 64);
            }
        }
        Self {
            bits,
            pixels,
            color,
            contrast,
        }
    }
    fn encode(&self) -> Vec<u8> {
        self.bits
            .iter()
            .flat_map(|b| b.to_le_bytes())
            .chain(self.pixels)
            .chain(self.color)
            .chain([self.contrast])
            .collect()
    }
    fn decode(bytes: &[u8]) -> Option<Self> {
        if bytes.len() != 308 {
            return None;
        }
        let pixels = bytes[48..304].try_into().ok()?;
        Some(Self {
            bits: std::array::from_fn(|i| {
                u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap())
            }),
            pixels,
            color: bytes[304..307].try_into().ok()?,
            contrast: bytes[307],
        })
    }
    fn score(&self, other: &Self) -> Option<i64> {
        // Flat images have no reliable structure and can form dense cliques.
        let contrast = self.contrast.min(other.contrast);
        if contrast < 2
            || (contrast < 12
                && self
                    .color
                    .iter()
                    .zip(other.color)
                    .any(|(&a, b)| a.abs_diff(b) > 12))
        {
            return None;
        }
        let dist = |i: usize| (self.bits[i] ^ other.bits[i]).count_ones();
        let p: u32 = (0..4).map(dist).sum();
        let d = dist(4) + dist(5);
        if p > 72 && d > 26 {
            return None;
        }
        let mut delta = 0u32;
        let mut changed = 0;
        for (&a, &b) in self.pixels.iter().zip(&other.pixels) {
            let diff = a.abs_diff(b);
            delta += diff as u32;
            changed += i64::from(diff > 36);
        }
        let score = 100 - (delta / 256) as i64 - changed / 5 - (p.min(d * 2) / 8) as i64;
        (score >= 70).then_some(score)
    }
}

impl JobHandler for Analysis {
    fn kind(&self) -> &'static str {
        "similarity"
    }
    fn execute(&self, c: JobContext) -> Result<JobStep, KError> {
        self.run(&c, || c.should_yield())
    }
}

impl Analysis {
    fn run(
        &self,
        c: &JobContext,
        mut should_yield: impl FnMut() -> bool,
    ) -> Result<JobStep, KError> {
        let now = Utc::now().timestamp();
        let conn = self.db.get().map_err(|e| e.to_string())?;
        let limit = c.batch_size;
        let read = |r: &rusqlite::Row<'_>| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, Option<String>>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, Option<bool>>(3)?.unwrap_or(false),
            ))
        };
        let mut retries = conn
            .prepare(
                "SELECT i.id,i.hash,i.file_path,(i.file_type<>7 AND i.height BETWEEN 1 AND 359)
             FROM item_fingerprints f JOIN similarity_items i ON i.id=f.item_id
             WHERE f.algorithm_version=?1 AND f.fingerprint IS NULL AND f.retry_at<=?2
             ORDER BY f.retry_at,f.item_id LIMIT ?3",
            )?
            .query_map(params![VERSION, now, limit], read)?
            .collect::<Result<Vec<_>, _>>()?;
        // Alternate the first slot so even a one-item budget progresses on both queues.
        let retry_first = !c.checkpoint["retry_first"].as_bool().unwrap_or(false);
        let reserve = if limit == 1 {
            usize::from(retry_first)
        } else {
            (limit / 8).max(1)
        }
        .min(retries.len());
        let mut pending=conn.prepare(
            "SELECT i.id,i.hash,i.file_path,(i.file_type<>7 AND i.height BETWEEN 1 AND 359)
             FROM similarity_items i LEFT JOIN item_fingerprints f ON f.item_id=i.id AND f.algorithm_version=?1
             WHERE f.item_id IS NULL ORDER BY i.id LIMIT ?2")?
            .query_map(params![VERSION,limit-reserve],read)?.collect::<Result<Vec<_>,_>>()?;
        retries.truncate(limit - pending.len());
        let position = if retry_first { 0 } else { pending.len().min(1) };
        pending.splice(position..position, retries);
        drop(conn);
        let mut known = Vec::new();
        let mut results = Vec::new();
        for (id, hash, file, small) in pending {
            if should_yield() {
                break;
            }
            let relative = std::path::Path::new(&file);
            let path = if small {
                self.items.source_path(relative)
            } else {
                self.items.snapshot_path(relative)
            };
            let waiting = !small && !path.is_file();
            let fp = if waiting {
                None
            } else {
                image::ImageReader::open(&path)
                    .ok()
                    .and_then(|mut reader| {
                        let mut limits = image::Limits::default();
                        limits.max_alloc = Some(32 * 1024 * 1024);
                        reader.limits(limits);
                        reader.decode().ok()
                    })
                    .map(Fingerprint::image)
            };
            let mut edges = Vec::new();
            let blob = if let Some(f) = fp {
                if known.is_empty() {
                    let conn = self.db.get().map_err(|e| e.to_string())?;
                    known=conn.prepare("SELECT f.item_id,f.fingerprint FROM item_fingerprints f JOIN similarity_items i ON i.id=f.item_id WHERE f.algorithm_version=? AND f.fingerprint IS NOT NULL")?
                        .query_map([VERSION],|r|Ok((r.get::<_,i64>(0)?,Fingerprint::decode(r.get_ref(1)?.as_blob()?))))?
                        .filter_map(|row|row.map(|(id,f)|f.map(|fp|(id,fp))).transpose()).collect::<Result<Vec<_>,_>>()?;
                }
                for (other, prior) in &known {
                    if *other != id
                        && let Some(score) = f.score(prior)
                    {
                        edges.push((*other, score));
                    }
                }
                let bytes = f.encode();
                known.push((id, f));
                Some(bytes)
            } else {
                None
            };
            results.push((id, hash, blob, edges, waiting.then_some(path)));
        }
        if !results.is_empty() {
            let mut conn = self.db.get().map_err(|e| e.to_string())?;
            let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
            if !tx.query_row(
                "SELECT EXISTS(SELECT 1 FROM jobs WHERE id=? AND status='running' AND worker_id=?)",
                params![c.job_id, c.lease_id],
                |r| r.get::<_, bool>(0),
            )? {
                return Err(KError::Conflict("分析任务已过期".into()));
            }
            let count = results.len();
            let mut changed = false;
            for (id, hash, blob, edges, waiting) in results {
                if !tx.query_row(
                    "SELECT EXISTS(SELECT 1 FROM similarity_items WHERE id=? AND hash IS ?)",
                    params![id, hash],
                    |r| r.get::<_, bool>(0),
                )? {
                    continue;
                }
                if let Some(path) = waiting {
                    // A concurrent snapshot job may have finished before this write transaction.
                    if path.is_file() {
                        tx.execute(
                            "INSERT OR REPLACE INTO item_fingerprints VALUES(?,?,NULL,0,0)",
                            params![id, VERSION],
                        )?;
                        continue;
                    }
                    tx.execute(
                        "INSERT INTO item_fingerprints VALUES(?1,?2,NULL,0,?3+
                            CASE WHEN ?1 IN (SELECT item_id FROM similarity_snapshot_failures) THEN 86400 ELSE 300 END)
                         ON CONFLICT(item_id) DO UPDATE SET algorithm_version=?2,fingerprint=NULL,attempts=0,
                            retry_at=CASE WHEN algorithm_version=?2 THEN MAX(excluded.retry_at,?3+3600)
                                          ELSE excluded.retry_at END",
                        params![id, VERSION, now],
                    )?;
                    continue;
                }
                if blob.is_none() {
                    tx.execute("INSERT INTO item_fingerprints VALUES(?1,?2,NULL,1,?3+60) ON CONFLICT(item_id) DO UPDATE SET algorithm_version=?2,fingerprint=NULL,attempts=attempts+1,retry_at=?3+MIN(86400,60*(1<<MIN(attempts,10)))",params![id,VERSION,now])?;
                    continue;
                }
                tx.execute(
                    "INSERT OR REPLACE INTO item_fingerprints VALUES(?,?,?,0,0)",
                    params![id, VERSION, blob],
                )?;
                for (other, score) in edges {
                    changed |= tx.execute("INSERT INTO item_similarity_pairs(item_id_a,item_id_b,algorithm_version,score,discovered_at) SELECT ?1,?2,?3,?4,?5 WHERE EXISTS(SELECT 1 FROM similarity_items WHERE id=?6) ON CONFLICT(item_id_a,item_id_b) DO UPDATE SET algorithm_version=?3,score=?4,discovered_at=?5 WHERE algorithm_version!=?3 OR score IS NOT ?4",params![id.min(other),id.max(other),VERSION,score,now,other])?>0;
                }
            }
            if changed {
                bump(&tx)?;
            }
            tx.commit()?;
            drop(conn);
            self.jobs.update_checkpoint_claimed(
                &c.job_id,
                c.lease_id.as_deref(),
                &serde_json::json!({"last_batch":count,"retry_first":retry_first}),
                count,
                count,
                None,
            )?;
        }
        Ok(JobStep::Reschedule(
            Utc::now().timestamp() + c.schedule_interval_seconds.max(1) as i64,
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;
    use image::{GrayImage, ImageFormat, Luma};
    #[test]
    fn low_contrast_needs_color_and_flat_images_never_link() {
        let make = |c: u8, b: u8| {
            Fingerprint::image(DynamicImage::ImageRgb8(image::RgbImage::from_fn(
                32,
                32,
                |x, _| {
                    let d = if x < 16 { 0 } else { b };
                    image::Rgb([c + d, 100 + d, 100 + d])
                },
            )))
        };
        let flat = make(100, 0);
        assert_eq!(flat.score(&flat), None);
        let a = make(100, 10);
        let b = Fingerprint::decode(&a.encode()).unwrap();
        assert_eq!(a.score(&b), Some(100));
        assert_eq!(a.score(&make(150, 10)), None);
    }
    #[test]
    fn missing_snapshot_waits_and_timeout_preserves_completed_work() {
        let db = TestDatabase::new();
        let service = Analysis {
            db: db.pool.clone(),
            items: ItemService::new(db.pool.clone(), db.config()),
            jobs: JobService::new(db.pool.clone()),
        };
        let conn = db.pool.get().unwrap();
        conn.execute("INSERT INTO jobs(id,kind,status,trigger_type,worker_id,created_at) VALUES('test','similarity','running','periodic','worker',0)",[]).unwrap();
        for n in [400, 420, 440] {
            let image = GrayImage::from_fn(n, n, |x, y| Luma([if x > y { 20 } else { 230 }]));
            let mut bytes = std::io::Cursor::new(Vec::new());
            image.write_to(&mut bytes, ImageFormat::Png).unwrap();
            service.items.insert_from_bytes(bytes.get_ref(), 1).unwrap();
        }
        let ids = service.items.list_item_ids().unwrap();
        for &id in &ids {
            service.items.generate_item_derivatives(id).unwrap();
        }
        let file: String = conn
            .query_row(
                "SELECT file_path FROM items WHERE id=(SELECT min(id) FROM items)",
                [],
                |r| r.get(0),
            )
            .unwrap();
        std::fs::remove_file(service.items.snapshot_path(std::path::Path::new(&file))).unwrap();
        let mut c = JobContext::new(
            "test".into(),
            serde_json::Value::Null,
            serde_json::Value::Null,
            10,
        );
        c.lease_id = Some("worker".into());
        let mut checks = 0;
        service
            .run(&c, || {
                checks += 1;
                checks > 2
            })
            .unwrap();
        let stats = || {
            conn.query_row(
                "SELECT count(*),count(fingerprint),sum(attempts) FROM item_fingerprints",
                [],
                |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                },
            )
            .unwrap()
        };
        assert_eq!(stats(), (2, 1, 0));
        service.run(&c, || false).unwrap();
        assert_eq!(stats(), (3, 2, 0));
        let first = *ids.iter().min().unwrap();
        let due = || {
            conn.query_row(
                "SELECT retry_at FROM item_fingerprints WHERE item_id=?",
                [first],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
        };
        let progress = || {
            crate::service::similarity::Similarity::new(db.pool.clone())
                .list(Default::default())
                .unwrap()
        };
        assert_eq!(progress()["waiting_snapshots"], 1);
        conn.execute("UPDATE item_fingerprints SET retry_at=0", [])
            .unwrap();
        service.run(&c, || false).unwrap();
        assert!(due() >= Utc::now().timestamp() + 3595);
        let checkpoint = serde_json::json!({"failures":[{"item_id":first,"abandoned":true}]});
        conn.execute("INSERT OR REPLACE INTO jobs(id,kind,status,trigger_type,checkpoint,created_at) VALUES('periodic-snapshot-0','generate_missing_snapshots','queued','periodic',?,0)",[checkpoint.to_string()]).unwrap();
        assert_eq!(progress()["failed_snapshots"], 1);
        assert_eq!(progress()["waiting_snapshots"], 0);
        conn.execute("UPDATE item_fingerprints SET retry_at=0", [])
            .unwrap();
        service.run(&c, || false).unwrap();
        assert!(due() >= Utc::now().timestamp() + 86395);
        service.items.generate_item_derivatives(first).unwrap();
        assert_eq!(due(), 0);
        assert_eq!(progress()["failed_snapshots"], 0);
        conn.execute("DELETE FROM item_fingerprints WHERE item_id<>?", [first])
            .unwrap();
        c.batch_size = 1;
        c.checkpoint = serde_json::json!({"retry_first":true});
        service.run(&c, || false).unwrap();
        assert_eq!(stats(), (2, 1, 0));
        c.checkpoint = serde_json::json!({"retry_first":false});
        service.run(&c, || false).unwrap();
        assert_eq!(stats(), (2, 2, 0));
        assert_eq!(progress()["failed_snapshots"], 0);
        service.run(&c, || false).unwrap();
        assert_eq!(stats(), (3, 3, 0));
    }
    #[test]
    fn local_change_matches_but_opposite_layout_does_not() {
        let picture = |invert: bool, patch: bool| {
            Fingerprint::image(DynamicImage::ImageLuma8(GrayImage::from_fn(
                128,
                128,
                |x, y| {
                    let changed = patch && (30..44).contains(&x) && (50..66).contains(&y);
                    Luma([if (x > y) ^ invert ^ changed { 20 } else { 230 }])
                },
            )))
        };
        let a = picture(false, false);
        assert!(a.score(&picture(false, true)).is_some());
        assert!(a.score(&picture(true, false)).is_none());
    }
    #[test]
    fn worker_indexes_resizes_incrementally() {
        let db = TestDatabase::new();
        let service = Analysis {
            db: db.pool.clone(),
            items: ItemService::new(db.pool.clone(), db.config()),
            jobs: JobService::new(db.pool.clone()),
        };
        let conn = db.pool.get().unwrap();
        conn.execute("INSERT INTO jobs(id,kind,status,trigger_type,worker_id,created_at) VALUES('test','similarity','running','periodic','worker',0)",[]).unwrap();
        let insert = |n| {
            let image = GrayImage::from_fn(n, n, |x, y| Luma([if x > y { 20 } else { 230 }]));
            let mut bytes = std::io::Cursor::new(Vec::new());
            image.write_to(&mut bytes, ImageFormat::Png).unwrap();
            service.items.insert_from_bytes(bytes.get_ref(), 1).unwrap();
        };
        let run = || {
            let mut ctx = JobContext::new(
                "test".into(),
                serde_json::Value::Null,
                serde_json::Value::Null,
                10,
            );
            ctx.lease_id = Some("worker".into());
            service.execute(ctx).unwrap();
        };
        insert(64);
        run();
        insert(128);
        run();
        assert_eq!(
            conn.query_row(
                "SELECT count(*) FROM item_similarity_pairs WHERE score>=85",
                [],
                |r| r.get::<_, usize>(0)
            )
            .unwrap(),
            1
        );

        let ids = service
            .items
            .list_item_ids()
            .unwrap()
            .into_iter()
            .map(i64::from)
            .collect::<Vec<_>>();
        service.items.create_diff_group(ids[0], &ids).unwrap();
        insert(192);
        run();
        let pairs = || {
            conn.query_row("SELECT count(*) FROM item_similarity_pairs", [], |r| {
                r.get::<_, usize>(0)
            })
            .unwrap()
        };
        assert_eq!(pairs(), 1);
        conn.execute("DELETE FROM item_fingerprints", []).unwrap();
        run();
        assert_eq!(
            conn.query_row("SELECT count(*) FROM item_fingerprints", [], |r| r
                .get::<_, usize>(0))
                .unwrap(),
            1
        );
        service.items.dissolve_diff_group_by_item(ids[0]).unwrap();
        run();
        assert_eq!(pairs(), 3);
    }
}
