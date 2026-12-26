use super::*;
use crate::common::file_type::FileType;
use crate::service::{item_service::ItemService, item_tag_service::ItemTagService};
use crate::test_support::TestDatabase;
use std::sync::atomic::{AtomicUsize, Ordering};

fn system(
    db: &TestDatabase,
    config: EventConfig,
    f: impl Fn(&mut EventSystem),
) -> (EventPublisher, JobService) {
    let jobs = JobService::new(db.pool.clone());
    let mut system = EventSystem::new(config);
    f(&mut system);
    let publisher = system.build(jobs.clone()).unwrap();
    EventDispatcher {
        publisher: publisher.clone(),
        db: db.pool.clone(),
    }
    .ensure_job()
    .unwrap();
    (publisher, jobs)
}
fn count(db: &TestDatabase) -> i64 {
    db.pool
        .get()
        .unwrap()
        .query_row("SELECT COUNT(*) FROM internal_events", [], |r| r.get(0))
        .unwrap()
}
fn record(db: &TestDatabase, p: &EventPublisher, id: i64) {
    let mut conn = db.pool.get().unwrap();
    let tx = conn.transaction().unwrap();
    p.record_tx(
        &tx,
        Uuid::new_v4(),
        1,
        EventPayload::ItemTagsChanged(vec![id]),
    )
    .unwrap();
    tx.commit().unwrap();
}
fn execute(db: &TestDatabase, p: &EventPublisher, jobs: &JobService) -> String {
    let lease = Uuid::new_v4().to_string();
    let (id, kind, payload, checkpoint) = jobs.claim_next(&lease).unwrap().expect("due job");
    assert_eq!(kind, JOB_KIND);
    let mut context = JobContext::new(id.clone(), payload, checkpoint, 32);
    context.lease_id = Some(lease.clone());
    context.execution_config = jobs.get(&id).unwrap().unwrap().execution_config;
    EventDispatcher {
        publisher: p.clone(),
        db: db.pool.clone(),
    }
    .execute(context)
    .unwrap();
    assert!(
        jobs.requeue_claimed(&id, Some(&lease), Some(chrono::Utc::now().timestamp() + 60))
            .unwrap()
    );
    lease
}
pub(crate) fn run_due(db: &TestDatabase, p: &EventPublisher, jobs: &JobService) {
    let conn = db.pool.get().unwrap();
    let rows: Vec<(String, String)> = conn
        .prepare(
            "SELECT id,consumers_json FROM internal_events WHERE status IN ('pending','retrying')",
        )
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    for (id, json) in rows {
        let mut cs: Vec<Consumer> = serde_json::from_str(&json).unwrap();
        for c in &mut cs {
            if c.active() {
                c.next_attempt_at = now_ms() - 1;
            }
        }
        conn.execute(
            "UPDATE internal_events SET next_attempt_at=?1,consumers_json=?2 WHERE id=?3",
            params![now_ms() - 1, serde_json::to_string(&cs).unwrap(), id],
        )
        .unwrap();
    }
    conn.execute("UPDATE jobs SET scheduled_at=0 WHERE id=?1", [JOB_ID])
        .unwrap();
    drop(conn);
    execute(db, p, jobs);
}
fn status(db: &TestDatabase) -> (String, u32, Vec<Consumer>) {
    let (s, n, json): (String, u32, String) = db
        .pool
        .get()
        .unwrap()
        .query_row(
            "SELECT status,retry_count,consumers_json FROM internal_events LIMIT 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .unwrap();
    (s, n, serde_json::from_str(&json).unwrap())
}

#[test]
fn independent_events_keep_identity_deadlines_and_singleton_job() {
    let db = TestDatabase::new();
    let (p, j) = system(&db, EventConfig::default(), |s| {
        s.register("tags", EventKind::ItemTagsChanged, |_| {
            HookResult::Succeeded
        })
        .unwrap()
    });
    record(&db, &p, 41);
    record(&db, &p, 41);
    let conn = db.pool.get().unwrap();
    let ids: Vec<(String, i64, i64)> = conn
        .prepare("SELECT id,occurred_at,trigger_at FROM internal_events")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0].0, ids[1].0);
    for (_, created, due) in ids {
        assert_eq!(due - created, 3000);
    }
    assert_eq!(
        conn.query_row(
            "SELECT COUNT(*) FROM jobs WHERE kind='dispatch_events'",
            [],
            |r| r.get::<_, i64>(0)
        )
        .unwrap(),
        1
    );
    drop(conn);
    EventDispatcher {
        publisher: p.clone(),
        db: db.pool.clone(),
    }
    .ensure_job()
    .unwrap();
    run_due(&db, &p, &j);
    assert_eq!(
        db.pool
            .get()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM internal_events WHERE status='succeeded'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn no_early_execution_even_when_job_runs_now_and_restart_preserves_deadline() {
    let db = TestDatabase::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let (p, j) = system(
        &db,
        EventConfig {
            delay_ms: 60000,
            ..Default::default()
        },
        move |s| {
            let c = c.clone();
            s.register("tags", EventKind::ItemTagsChanged, move |_| {
                c.fetch_add(1, Ordering::SeqCst);
                HookResult::Succeeded
            })
            .unwrap();
        },
    );
    record(&db, &p, 1);
    j.run_now(JOB_ID).unwrap();
    execute(&db, &p, &j);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
    let deadline: i64 = db
        .pool
        .get()
        .unwrap()
        .query_row("SELECT trigger_at FROM internal_events", [], |r| r.get(0))
        .unwrap();
    let jobs = JobService::new(db.pool.clone());
    EventDispatcher {
        publisher: p.clone(),
        db: db.pool.clone(),
    }
    .ensure_job()
    .unwrap();
    assert_eq!(
        db.pool
            .get()
            .unwrap()
            .query_row("SELECT trigger_at FROM internal_events", [], |r| r
                .get::<_, i64>(0))
            .unwrap(),
        deadline
    );
    run_due(&db, &p, &jobs);
    assert_eq!(calls.load(Ordering::SeqCst), 1);
}

#[test]
fn business_and_events_rollback_together_including_record_failure() {
    let db = TestDatabase::new();
    let item = db.insert_item("one", FileType::PNG);
    let tag = db.insert_tag("x");
    let (p, _) = system(&db, EventConfig::default(), |s| {
        s.register("tags", EventKind::ItemTagsChanged, |_| {
            HookResult::Succeeded
        })
        .unwrap()
    });
    let service = ItemTagService::new(db.pool.clone()).with_events(p.clone());
    db.pool.get().unwrap().execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON internal_events BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    assert!(service.bind_tag(item, tag, 1).is_err());
    assert!(db.item_tag_ids(item).is_empty());
    assert_eq!(count(&db), 0);
    db.pool
        .get()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_event;")
        .unwrap();
    service.bind_tag(item, tag, 1).unwrap();
    assert_eq!(count(&db), 1);
    service.bind_tag(item, tag, 1).unwrap();
    assert_eq!(count(&db), 1);
    assert!(
        service
            .sync_tags_for_items(&[item], &[999999], 1, true)
            .is_err()
    );
    assert_eq!(count(&db), 1);
    let mut conn = db.pool.get().unwrap();
    let tx = conn.transaction().unwrap();
    p.record_tx(
        &tx,
        Uuid::new_v4(),
        1,
        EventPayload::ItemTagsChanged(vec![item]),
    )
    .unwrap();
    tx.rollback().unwrap();
    assert_eq!(count(&db), 1);
}

#[test]
fn undo_is_checked_at_execution_for_each_independent_event() {
    let db = TestDatabase::new();
    let item = db.insert_item("one", FileType::PNG);
    let tag = db.insert_tag("x");
    let pool = db.pool.clone();
    let (p, j) = system(&db, EventConfig::default(), move |s| {
        let pool = pool.clone();
        s.register("tags", EventKind::ItemTagsChanged, move |_| {
            let active: bool = pool
                .get()
                .unwrap()
                .query_row("SELECT EXISTS(SELECT 1 FROM item_tags)", [], |r| r.get(0))
                .unwrap();
            assert!(!active);
            HookResult::Skipped("condition_changed")
        })
        .unwrap();
    });
    let service = ItemTagService::new(db.pool.clone()).with_events(p.clone());
    service.bind_tag(item, tag, 1).unwrap();
    service.sync_tags_for_items(&[item], &[], 1, true).unwrap();
    assert_eq!(count(&db), 2);
    run_due(&db, &p, &j);
    assert_eq!(
        db.pool
            .get()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM internal_events WHERE status='skipped'",
                [],
                |r| r.get::<_, i64>(0)
            )
            .unwrap(),
        2
    );
}

#[test]
fn only_failed_consumers_retry_and_preserve_event_id() {
    let db = TestDatabase::new();
    let good = Arc::new(AtomicUsize::new(0));
    let bad = Arc::new(AtomicUsize::new(0));
    let ids = Arc::new(Mutex::new(vec![]));
    let (g, b, i) = (good.clone(), bad.clone(), ids.clone());
    let (p, j) = system(&db, EventConfig::default(), move |s| {
        let g = g.clone();
        s.register("good", EventKind::ItemTagsChanged, move |_| {
            g.fetch_add(1, Ordering::SeqCst);
            HookResult::Succeeded
        })
        .unwrap();
        let b = b.clone();
        let i = i.clone();
        s.register("retry", EventKind::ItemTagsChanged, move |e| {
            i.lock().unwrap().push(e.id);
            if b.fetch_add(1, Ordering::SeqCst) == 0 {
                HookResult::Retryable("timeout")
            } else {
                HookResult::Succeeded
            }
        })
        .unwrap();
    });
    record(&db, &p, 1);
    run_due(&db, &p, &j);
    assert_eq!(status(&db).0, "retrying");
    run_due(&db, &p, &j);
    assert_eq!(status(&db).0, "succeeded");
    assert_eq!(status(&db).1, 1);
    assert_eq!(good.load(Ordering::SeqCst), 1);
    assert_eq!(bad.load(Ordering::SeqCst), 2);
    let ids = ids.lock().unwrap();
    assert_eq!(ids[0], ids[1]);
}

#[test]
fn retry_limit_permanent_failure_and_panic_are_isolated() {
    let db = TestDatabase::new();
    let permanent = Arc::new(AtomicUsize::new(0));
    let a = permanent.clone();
    let (p, j) = system(
        &db,
        EventConfig {
            max_retries: 1,
            ..Default::default()
        },
        move |s| {
            s.register("panic", EventKind::ItemTagsChanged, |_| {
                panic!("test panic")
            })
            .unwrap();
            let a = a.clone();
            s.register("permanent", EventKind::ItemTagsChanged, move |_| {
                a.fetch_add(1, Ordering::SeqCst);
                HookResult::PermanentFailure("invalid")
            })
            .unwrap();
            s.register("ok", EventKind::ItemTagsChanged, |_| HookResult::Succeeded)
                .unwrap();
        },
    );
    record(&db, &p, 1);
    run_due(&db, &p, &j);
    run_due(&db, &p, &j);
    let (state, retries, cs) = status(&db);
    assert_eq!(state, "failed");
    assert_eq!(retries, 1);
    assert_eq!(cs[0].attempt_count, 2);
    assert_eq!(permanent.load(Ordering::SeqCst), 1);
    assert_eq!(cs[2].status, ConsumerStatus::Succeeded);
}

#[test]
fn zero_retries_and_missing_or_incompatible_consumers_terminate() {
    let db = TestDatabase::new();
    let (p, j) = system(
        &db,
        EventConfig {
            max_retries: 0,
            ..Default::default()
        },
        |s| {
            s.register("tags", EventKind::ItemTagsChanged, |_| {
                HookResult::Retryable("timeout")
            })
            .unwrap()
        },
    );
    record(&db, &p, 1);
    run_due(&db, &p, &j);
    assert_eq!(status(&db).0, "failed");
    assert_eq!(status(&db).2[0].attempt_count, 1);
    db.pool
        .get()
        .unwrap()
        .execute("DELETE FROM internal_events", [])
        .unwrap();
    record(&db, &p, 2);
    let empty = EventSystem::default().build(j.clone()).unwrap();
    run_due(&db, &empty, &j);
    assert_eq!(
        status(&db).2[0].last_error_code.as_deref(),
        Some("consumer_unavailable")
    );
    db.pool
        .get()
        .unwrap()
        .execute("DELETE FROM internal_events", [])
        .unwrap();
    record(&db, &p, 3);
    db.pool
        .get()
        .unwrap()
        .execute("UPDATE internal_events SET schema_version=99", [])
        .unwrap();
    run_due(&db, &p, &j);
    assert_eq!(
        status(&db).2[0].last_error_code.as_deref(),
        Some("unsupported_event")
    );
}

#[test]
fn stale_lease_recovers_counted_attempt_and_cannot_save_result() {
    let db = TestDatabase::new();
    let (p, j) = system(
        &db,
        EventConfig {
            max_retries: 1,
            ..Default::default()
        },
        |s| {
            s.register("tags", EventKind::ItemTagsChanged, |_| {
                HookResult::Succeeded
            })
            .unwrap()
        },
    );
    record(&db, &p, 1);
    db.pool
        .get()
        .unwrap()
        .execute("UPDATE internal_events SET next_attempt_at=0", [])
        .unwrap();
    j.run_now(JOB_ID).unwrap();
    j.claim_next("old").unwrap().unwrap();
    let dispatcher = EventDispatcher {
        publisher: p.clone(),
        db: db.pool.clone(),
    };
    let mut event = dispatcher.claim("old").unwrap().unwrap();
    event.consumers[0].status = ConsumerStatus::Running;
    event.consumers[0].attempt_count = 1;
    event.consumers[0].next_attempt_at = 0;
    dispatcher.save_progress(&event, "old").unwrap();
    // An active owner must not be reset by another lease.
    assert!(dispatcher.recover("other").is_err());
    db.pool
        .get()
        .unwrap()
        .execute("UPDATE jobs SET heartbeat_at=0 WHERE id=?1", [JOB_ID])
        .unwrap();
    j.recover_stale(60).unwrap();
    j.claim_next("new").unwrap().unwrap();
    assert!(dispatcher.save_progress(&event, "old").is_err());
    dispatcher.recover("new").unwrap();
    let recovered = dispatcher.claim("new").unwrap().unwrap();
    dispatcher
        .process(recovered, "new", &serde_json::Value::Null)
        .unwrap();
    assert_eq!(status(&db).0, "succeeded");
    assert_eq!(status(&db).2[0].attempt_count, 2);
}

#[test]
fn scheduling_pause_resume_and_requeue_observe_new_earlier_event() {
    let db = TestDatabase::new();
    let (p, j) = system(&db, EventConfig::default(), |s| {
        s.register("tags", EventKind::ItemTagsChanged, |_| {
            HookResult::Succeeded
        })
        .unwrap()
    });
    j.set_paused(JOB_ID, true).unwrap();
    record(&db, &p, 1);
    assert!(j.claim_next("paused").unwrap().is_none());
    assert!(j.delete(JOB_ID).is_err());
    assert!(j.request_cancel(JOB_ID).is_err());
    j.set_paused(JOB_ID, false).unwrap();
    j.claim_next("owner").unwrap().unwrap();
    record(&db, &p, 2);
    // Requeue ignores an outdated handler estimate, computing the real deadline atomically.
    j.requeue_claimed(
        JOB_ID,
        Some("owner"),
        Some(chrono::Utc::now().timestamp() + 3600),
    )
    .unwrap();
    let record = j.get(JOB_ID).unwrap().unwrap();
    assert!(record.scheduled_at.unwrap() <= chrono::Utc::now().timestamp() + 4);
    assert!(j.next_poll_delay() <= std::time::Duration::from_secs(4));
    assert_eq!(
        record.category,
        crate::service::job_service::JobCategory::Background
    );
}

#[test]
fn retention_only_removes_expired_terminal_events() {
    let db = TestDatabase::new();
    let (p, j) = system(&db, EventConfig::default(), |s| {
        s.register("tags", EventKind::ItemTagsChanged, |_| {
            HookResult::Succeeded
        })
        .unwrap()
    });
    record(&db, &p, 1);
    run_due(&db, &p, &j);
    record(&db, &p, 2);
    let conn = db.pool.get().unwrap();
    conn.execute(
        "UPDATE internal_events SET finished_at=0 WHERE status='succeeded'",
        [],
    )
    .unwrap();
    drop(conn);
    j.run_now(JOB_ID).unwrap();
    execute(&db, &p, &j);
    assert_eq!(count(&db), 1);
    assert_eq!(status(&db).0, "pending");
}

#[test]
fn ordinary_import_event_failure_removes_new_file_and_rolls_back_item() {
    let db = TestDatabase::new();
    let (p, j) = system(&db, EventConfig::default(), |s| {
        s.register("imports", EventKind::ItemsImported, |_| {
            HookResult::Succeeded
        })
        .unwrap()
    });
    let service = ItemService::new(db.pool.clone(), db.config()).with_events(p.clone());
    let mut png = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(2, 2, image::Rgb([2, 3, 4])))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let bytes = png.into_inner();
    db.pool.get().unwrap().execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON internal_events BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    assert!(
        service
            .insert_with_source_url_return_id_at(&bytes, 1, Some("test"), None, 1, 1)
            .is_err()
    );
    assert_eq!(
        db.pool
            .get()
            .unwrap()
            .query_row("SELECT COUNT(*) FROM items", [], |r| r.get::<_, i64>(0))
            .unwrap(),
        0
    );
    db.pool
        .get()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_event;")
        .unwrap();
    let item = service
        .insert_with_source_url_return_id_at(&bytes, 1, Some("test"), None, 1, 1)
        .unwrap();
    assert_eq!(
        service
            .insert_with_source_url_return_id_at(&bytes, 1, Some("test"), None, 1, 1)
            .unwrap(),
        item
    );
    assert_eq!(count(&db), 2);
    db.pool
        .get()
        .unwrap()
        .execute("UPDATE items SET deleted_at=1 WHERE id=?1", [item])
        .unwrap();
    assert_eq!(
        service
            .insert_with_source_url_return_id_at(&bytes, 1, Some("test"), None, 1, 1)
            .unwrap(),
        item
    );
    let jsons: Vec<String> = db
        .pool
        .get()
        .unwrap()
        .prepare("SELECT payload_json FROM internal_events ORDER BY rowid")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect();
    let outcomes: Vec<_> = jsons
        .iter()
        .map(|j| match serde_json::from_str::<EventPayload>(j).unwrap() {
            EventPayload::ItemsImported(i) => i[0].outcome,
            _ => panic!("wrong kind"),
        })
        .collect();
    assert_eq!(
        outcomes,
        vec![
            ImportOutcome::Created,
            ImportOutcome::Reused,
            ImportOutcome::Restored
        ]
    );
    run_due(&db, &p, &j);
}

#[test]
fn no_subscribers_payload_limits_config_and_registration() {
    let db = TestDatabase::new();
    let jobs = JobService::new(db.pool.clone());
    let empty = EventSystem::default().build(jobs.clone()).unwrap();
    record(&db, &empty, 1);
    assert_eq!(count(&db), 0);
    let mut s = EventSystem::default();
    s.register("tags", EventKind::ItemTagsChanged, |_| {
        HookResult::Succeeded
    })
    .unwrap();
    assert!(
        s.register("tags", EventKind::ItemTagsChanged, |_| {
            HookResult::Succeeded
        })
        .is_err()
    );
    assert!(
        s.register("bad!", EventKind::ItemTagsChanged, |_| {
            HookResult::Succeeded
        })
        .is_err()
    );
    let p = s.build(jobs).unwrap();
    let mut conn = db.pool.get().unwrap();
    assert!(
        p.record_tx(
            &conn,
            Uuid::new_v4(),
            1,
            EventPayload::ItemTagsChanged(vec![1])
        )
        .is_err()
    );
    let tx = conn.transaction().unwrap();
    assert!(
        p.record_tx(
            &tx,
            Uuid::new_v4(),
            1,
            EventPayload::ItemTagsChanged(vec![1; 257])
        )
        .is_err()
    );
    assert!(
        EventConfig {
            max_retries: 11,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert!(
        EventConfig {
            terminal_retention_days: 0,
            ..Default::default()
        }
        .validate()
        .is_err()
    );
    assert_eq!(retry_delay_ms(1), 5000);
    assert_eq!(retry_delay_ms(3), 120000);
    assert_eq!(retry_delay_ms(10), 3600000);
}

#[test]
fn chunked_events_are_atomic_and_share_operation() {
    let db = TestDatabase::new();
    let (p, _) = system(&db, EventConfig::default(), |s| {
        s.register("tags", EventKind::ItemTagsChanged, |_| {
            HookResult::Succeeded
        })
        .unwrap()
    });
    let operation = Uuid::new_v4();
    let make_changes = || {
        let mut changes = changes::TagChanges::new(&p);
        for id in 1..=257 {
            changes.record(id, true);
        }
        changes
    };
    let mut conn = db.pool.get().unwrap();
    conn.execute_batch("CREATE TRIGGER reject_second_chunk BEFORE INSERT ON internal_events WHEN json_extract(NEW.payload_json,'$.ItemTagsChanged[0]')=257 BEGIN SELECT RAISE(ABORT,'second chunk'); END;").unwrap();
    {
        let tx = conn.transaction().unwrap();
        assert!(make_changes().record_tx(&tx, &p, operation, 1).is_err());
    }
    assert_eq!(count(&db), 0);
    conn.execute_batch("DROP TRIGGER reject_second_chunk")
        .unwrap();
    {
        let tx = conn.transaction().unwrap();
        make_changes().record_tx(&tx, &p, operation, 1).unwrap();
        tx.commit().unwrap();
    }
    let rows:Vec<(String,String)>=conn.prepare("SELECT operation_id,payload_json FROM internal_events ORDER BY json_array_length(json_extract(payload_json,'$.ItemTagsChanged')) DESC").unwrap().query_map([],|r|Ok((r.get(0)?,r.get(1)?))).unwrap().map(Result::unwrap).collect();
    assert_eq!(rows.len(), 2);
    assert!(rows.iter().all(|r| r.0 == operation.to_string()));
    assert_eq!(
        serde_json::from_str::<EventPayload>(&rows[0].1)
            .unwrap()
            .len(),
        256
    );
    assert_eq!(
        serde_json::from_str::<EventPayload>(&rows[1].1)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn single_connection_pool_group_changes_and_callback_reads_do_not_deadlock() {
    let mut db = TestDatabase::new();
    let path = db.config().storage_root().join("database.db");
    db.pool = crate::db::DbPool::builder()
        .max_size(1)
        .connection_timeout(std::time::Duration::from_secs(2))
        .build(crate::db::SqliteManager::new(&path))
        .unwrap();
    let cover = db.insert_item("cover", FileType::PNG);
    let member = db.insert_item("member", FileType::JPEG);
    let tag = db.insert_tag("tag");
    ItemService::new(db.pool.clone(), db.config())
        .create_diff_group(cover, &[cover, member])
        .unwrap();
    let pool = db.pool.clone();
    let (p, j) = system(&db, EventConfig::default(), move |s| {
        let pool = pool.clone();
        s.register("tags", EventKind::ItemTagsChanged, move |event| {
            let EventPayload::ItemTagsChanged(ids) = &event.payload else {
                panic!("wrong kind")
            };
            assert_eq!(ids, &vec![cover, member]);
            assert_eq!(
                pool.get()
                    .unwrap()
                    .query_row("SELECT COUNT(*) FROM item_tags", [], |r| r.get::<_, i64>(0))
                    .unwrap(),
                2
            );
            HookResult::Succeeded
        })
        .unwrap();
    });
    let writer_pool = crate::db::DbPool::builder()
        .max_size(1)
        .build(crate::db::SqliteManager::new(path))
        .unwrap();
    let (send, recv) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let mut c = writer_pool.get().unwrap();
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .unwrap();
        send.send(()).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(50));
        tx.commit().unwrap();
    });
    recv.recv().unwrap();
    ItemTagService::new(db.pool.clone())
        .with_events(p.clone())
        .sync_tags_for_items(&[member], &[tag], 1, true)
        .unwrap();
    writer.join().unwrap();
    run_due(&db, &p, &j);
    assert_eq!(status(&db).0, "succeeded");
}

#[test]
fn interrupted_last_attempt_is_terminal_without_extra_callback() {
    let db = TestDatabase::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let (p, j) = system(
        &db,
        EventConfig {
            max_retries: 0,
            ..Default::default()
        },
        move |s| {
            let c = c.clone();
            s.register("tags", EventKind::ItemTagsChanged, move |_| {
                c.fetch_add(1, Ordering::SeqCst);
                HookResult::Succeeded
            })
            .unwrap();
        },
    );
    record(&db, &p, 1);
    j.run_now(JOB_ID).unwrap();
    j.claim_next("old").unwrap().unwrap();
    db.pool
        .get()
        .unwrap()
        .execute("UPDATE internal_events SET next_attempt_at=0", [])
        .unwrap();
    let dispatcher = EventDispatcher {
        publisher: p.clone(),
        db: db.pool.clone(),
    };
    let mut stored = dispatcher.claim("old").unwrap().unwrap();
    stored.consumers[0].attempt_count = 1;
    stored.consumers[0].status = ConsumerStatus::Running;
    stored.consumers[0].next_attempt_at = 0;
    dispatcher.save_progress(&stored, "old").unwrap();
    db.pool
        .get()
        .unwrap()
        .execute("UPDATE jobs SET heartbeat_at=0 WHERE id=?1", [JOB_ID])
        .unwrap();
    j.recover_stale(60).unwrap();
    execute(&db, &p, &j);
    assert_eq!(status(&db).0, "failed");
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn continuation_and_deferral_do_not_consume_failure_retries() {
    let db = TestDatabase::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let c = calls.clone();
    let jobs = JobService::new(db.pool.clone());
    let mut system = EventSystem::new(EventConfig {
        max_retries: 0,
        ..Default::default()
    });
    system
        .register_context("pages", EventKind::ItemTagsChanged, move |_, ctx| {
            let n = c.fetch_add(1, Ordering::SeqCst);
            ctx.transaction(|tx| ctx.save(tx, serde_json::json!({"page":n}), Value::Null))
                .unwrap();
            if n < 3 {
                HookResult::Continue(now_ms())
            } else if n < 6 {
                HookResult::Defer(now_ms(), "rate_limited")
            } else {
                HookResult::Succeeded
            }
        })
        .unwrap();
    let publisher = system.build(jobs.clone()).unwrap();
    EventDispatcher {
        publisher: publisher.clone(),
        db: db.pool.clone(),
    }
    .ensure_job()
    .unwrap();
    record(&db, &publisher, 1);
    for _ in 0..10 {
        run_due(&db, &publisher, &jobs);
    }
    assert_eq!(status(&db).0, "succeeded");
    assert_eq!(status(&db).1, 0);
    assert_eq!(calls.load(Ordering::SeqCst), 7);
}

#[test]
fn concurrent_write_during_planning_restarts_without_publishing_stale_work() {
    let db = TestDatabase::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let (publisher, jobs) = system(
        &db,
        EventConfig {
            max_retries: 0,
            ..Default::default()
        },
        |system| {
            let calls = calls.clone();
            let pool = db.pool.clone();
            system.register_context("plan", EventKind::ItemTagsChanged, move |_,ctx| {
            let attempt = calls.fetch_add(1,Ordering::SeqCst);
            let ok=ctx.try_plan(|_| {
                if attempt==0 {
                    let writer=pool.get().unwrap();
                    writer.busy_timeout(std::time::Duration::ZERO).unwrap();
                    writer.execute("INSERT INTO tags(name,creator,is_delete,created_at,updated_at) VALUES('during-plan',1,0,1,1)",[]).unwrap();
                }
                Ok(attempt)
            }, |tx, prepared| {
                assert_eq!(prepared,1);
                ctx.save(tx,serde_json::json!({"page":1}),Value::Null)
            }).unwrap();
            if ok {HookResult::Succeeded} else {HookResult::Continue(now_ms()+5000)}
        }).unwrap();
        },
    );
    record(&db, &publisher, 1);
    run_due(&db, &publisher, &jobs);
    assert_eq!(status(&db).2[0].progress, Value::Null);
    run_due(&db, &publisher, &jobs);
    let (state, retries, consumers) = status(&db);
    assert_eq!((state.as_str(), retries), ("succeeded", 0));
    assert_eq!(consumers[0].progress, serde_json::json!({"page":1}));
    assert_eq!(calls.load(Ordering::SeqCst), 2);
}

#[test]
fn repeated_snapshot_conflicts_commit_only_the_fresh_single_step() {
    let db = TestDatabase::new();
    let calls = Arc::new(AtomicUsize::new(0));
    let (publisher, jobs) = system(&db, EventConfig::default(), |system| {
        let pool = db.pool.clone();
        let calls = calls.clone();
        system.register_context("plan", EventKind::ItemTagsChanged, move |_, ctx| {
            ctx.plan_transaction(|tx, limit| {
                let attempt = calls.fetch_add(1, Ordering::SeqCst);
                assert_eq!(limit, [8, 2, 1][attempt]);
                let seen: usize = tx.query_row("SELECT count(*) FROM tags WHERE name LIKE 'conflict-%'", [], |r| r.get(0)).unwrap();
                if attempt < 2 {
                    let writer = pool.get().unwrap();
                    writer.execute("INSERT INTO tags(name,creator,is_delete,created_at,updated_at) VALUES(?1,1,0,1,1)", [format!("conflict-{attempt}")]).unwrap();
                }
                Ok(seen)
            }, |tx, seen| {
                assert_eq!(seen, 2);
                ctx.save(tx, serde_json::json!({"seen":seen}), Value::Null)
            }).unwrap();
            HookResult::Succeeded
        }).unwrap();
    });
    record(&db, &publisher, 1);
    run_due(&db, &publisher, &jobs);
    let (state, retries, consumers) = status(&db);
    assert_eq!((state.as_str(), retries), ("succeeded", 0));
    assert_eq!(consumers[0].progress, serde_json::json!({"seen":2}));
    assert_eq!(calls.load(Ordering::SeqCst), 3);
}
