use super::*;
use crate::{
    events::EventDispatcher,
    service::{
        item_service::ItemService, item_tag_service::ItemTagService, job_service::JobService,
    },
    test_support::TestDatabase,
};
use std::collections::VecDeque;
#[derive(Default)]
struct FakeTelegram {
    calls: Mutex<Vec<(String, Value)>>,
    responses: Mutex<VecDeque<Result<Value, ApiError>>>,
    member: Mutex<Option<Value>>,
    after_send: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}
impl Telegram for FakeTelegram {
    fn request<'a>(
        &'a self,
        token: &'a str,
        method: &'a str,
        params: Value,
        upload: Option<Vec<telegram::Upload>>,
    ) -> telegram::ApiFuture<'a> {
        Box::pin(async move {
            self.calls
                .lock()
                .unwrap()
                .push((method.into(), params.clone()));
            Ok(match method {
                "getMe" => {
                    json!({"id":token.split(':').next().unwrap().parse::<i64>().unwrap(),"is_bot":true,"username":"picfolio_test_bot"})
                }
                "getWebhookInfo" => json!({"url":""}),
                "getChat" => {
                    json!({"id":params["chat_id"].as_str().unwrap().parse::<i64>().unwrap_or(-10001),"type":"supergroup"})
                }
                "getChatMember" => {
                    self.member.lock().unwrap().clone().unwrap_or_else(
                        || json!({"status":"administrator","can_post_messages":true}),
                    )
                }
                "deleteWebhook" => json!(true),
                m if m.starts_with("send") => {
                    for upload in upload.into_iter().flatten() {
                        assert!(!upload.bytes.is_empty());
                        assert!(
                            upload.filename.starts_with("preview")
                                || upload.filename.starts_with("item-")
                        );
                    }
                    if let Some(callback) = self.after_send.lock().unwrap().take() {
                        callback();
                    }
                    if let Some(value) = self.responses.lock().unwrap().pop_front() {
                        return value;
                    }
                    if method == "sendMediaGroup" {
                        json!(
                            params["media"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .enumerate()
                                .map(|(i, _)| json!({"message_id":1234+i}))
                                .collect::<Vec<_>>()
                        )
                    } else {
                        json!({"message_id":1234})
                    }
                }
                _ => json!([]),
            })
        })
    }
}
async fn setup(
    db: &TestDatabase,
) -> (ChannelService, Arc<FakeTelegram>, JobService, Channel, Room) {
    let api = Arc::new(FakeTelegram::default());
    let base = ChannelService::new(db.pool.clone(), db.config(), api.clone());
    let jobs = JobService::new(db.pool.clone());
    let mut system = EventSystem::new(crate::common::env::EventConfig {
        delay_ms: 10,
        ..Default::default()
    });
    base.register(&mut system).unwrap();
    let events = system.build(jobs.clone()).unwrap();
    EventDispatcher {
        publisher: events.clone(),
        db: db.pool.clone(),
    }
    .ensure_job()
    .unwrap();
    let service = base.with_events(events);
    let ch = service
        .save_channel(
            None,
            1,
            ChannelForm {
                name: "Bot".into(),
                token: Some("1001:abcdefghijklmnopqrstuv".into()),
                enabled: true,
                admin_user_ids: vec!["42".into()],
                expected_version: None,
            },
        )
        .await
        .unwrap();
    let room = service
        .save_room(
            None,
            RoomForm {
                channel_id: ch.id,
                kind: "group".into(),
                external_id: "-10001".into(),
                sub_id: String::new(),
                name: "图片群".into(),
                enabled: true,
                expected_version: None,
            },
        )
        .unwrap();
    let room = service.verify_room(room.id).await.unwrap();
    (service, api, jobs, ch, room)
}
fn subscription(room: i64, tag: i64) -> SubscriptionForm {
    SubscriptionForm {
        room_id: room,
        name: "风景".into(),
        enabled: true,
        triggers: vec!["item_tags_changed".into(), "items_imported_created".into()],
        condition: Condition {
            steps: vec![TagCondition {
                tag_ids: vec![tag],
                include_descendants: false,
                thumbnail_ready: false,
            }],
            ..Default::default()
        },
        template: "{{name}}\n{{tags}}".into(),
        media_mode: "preview".into(),
        expected_version: None,
    }
}
fn image(db: &TestDatabase, s: &ChannelService) -> i64 {
    colored_image(db, s, 3)
}
fn colored_image(db: &TestDatabase, s: &ChannelService, color: u8) -> i64 {
    let mut bytes = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(3, 3, image::Rgb([color, 4, 5])))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    ItemService::new(db.pool.clone(), db.config())
        .with_events(s.events.clone())
        .insert_with_source_url_return_id_at(&bytes.into_inner(), 1, Some("测试图片"), None, 1, 1)
        .unwrap()
}
fn drive(db: &TestDatabase, s: &ChannelService, j: &JobService) {
    {
        let c = db.pool.get().unwrap();
        c.execute(
            "UPDATE message_channels SET state_json=json_set(state_json,'$.cooldown_until',0)",
            [],
        )
        .unwrap();
        c.execute("UPDATE channel_chat_pacing SET next_send_at=0", [])
            .unwrap();
        c.execute(
            "UPDATE channel_rooms SET state_json=json_set(state_json,'$.cooldown_until',0)",
            [],
        )
        .unwrap();
    }
    crate::events::tests::run_due(db, &s.events, j);
}
fn sends(api: &FakeTelegram) -> usize {
    api.calls
        .lock()
        .unwrap()
        .iter()
        .filter(|(m, _)| m.starts_with("send"))
        .count()
}
fn last_send(db: &TestDatabase) -> (String, String, Value, i64) {
    let c = db.pool.get().unwrap();
    let (id,state,json,version):(String,String,String,i64)=c.query_row("SELECT id,status,consumers_json,version FROM internal_events WHERE kind='channel_send_requested' ORDER BY created_at DESC LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).unwrap();
    (id, state, serde_json::from_str(&json).unwrap(), version)
}
fn command(s: &ChannelService, user: Option<&str>, update: &str) -> Command {
    Command {
        channel_id: s.list_channels(&Query::default()).unwrap().items[0].id,
        update_id: update.into(),
        sender_user_id: user.map(str::to_string),
        sender_name: "用户".into(),
        chat_id: "-10001".into(),
        thread_id: String::new(),
        chat_kind: "group".into(),
        text: "/id@picfolio_test_bot".into(),
        directed: true,
        received_at: now_ms(),
    }
}
fn queue_command(db: &TestDatabase, s: &ChannelService, cmd: Command) {
    let mut c = db.pool.get().unwrap();
    let tx = c.transaction().unwrap();
    s.events
        .enqueue_tx(
            &tx,
            Uuid::new_v4(),
            1,
            EventPayload::ChannelCommandReceived(cmd),
            EventOptions {
                trigger_at: Some(now_ms()),
                ..Default::default()
            },
        )
        .unwrap();
    tx.commit().unwrap();
}

#[actix_web::test]
async fn credentials_are_encrypted_and_admin_ids_validate() {
    let db = TestDatabase::new();
    let (s, _, _, ch, _) = setup(&db).await;
    let c = db.pool.get().unwrap();
    let cipher: String = c
        .query_row(
            "SELECT encrypted_credentials FROM message_channels",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert!(!cipher.contains("abcdefghijkl"));
    assert_eq!(s.token(ch.id).unwrap(), "1001:abcdefghijklmnopqrstuv");
    assert!(!serde_json::to_string(&ch).unwrap().contains("abcdefghijkl"));
    assert!(
        s.save_channel(
            None,
            1,
            ChannelForm {
                name: "dup".into(),
                token: Some("1001:abcdefghijklmnopqrstuv".into()),
                enabled: true,
                admin_user_ids: vec![],
                expected_version: None
            }
        )
        .await
        .is_err()
    );
    assert!(
        s.save_channel(
            Some(ch.id),
            1,
            ChannelForm {
                name: "bad".into(),
                token: None,
                enabled: true,
                admin_user_ids: vec!["@name".into()],
                expected_version: Some(ch.version)
            }
        )
        .await
        .is_err()
    );
    assert!(s.token(ch.id + 1).is_err());
}

#[actix_web::test]
async fn subscriptions_are_independent_and_have_one_room() {
    let db = TestDatabase::new();
    let (s, _, _, _, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    let a = s
        .save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let b = s
        .save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let mut edit = subscription(r.id, tag);
    edit.enabled = false;
    edit.expected_version = Some(a.version);
    let updated = s.save_subscription(Some(a.id), 1, edit.clone()).unwrap();
    assert!(!updated.enabled);
    assert!(s.subscription(b.id).unwrap().enabled);
    assert_eq!(s.room(r.id).unwrap().version, r.version);
    assert!(matches!(
        s.save_subscription(Some(a.id), 1, edit),
        Err(KError::Conflict(_))
    ));
    let mut invalid = subscription(9999, tag);
    assert!(s.save_subscription(None, 1, invalid.clone()).is_err());
    invalid.room_id = r.id;
    invalid.condition.steps.push(TagCondition {
        tag_ids: vec![],
        include_descendants: false,
        thumbnail_ready: false,
    });
    assert!(s.save_subscription(None, 1, invalid).is_err());
    assert_eq!(
        s.list_subscriptions(&Query {
            room_id: Some(r.id),
            ..Default::default()
        })
        .unwrap()
        .total,
        2
    );
}

#[actix_web::test]
async fn matching_events_send_once_and_record_message_ids() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    s.save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let item = image(&db, &s);
    ItemTagService::new(db.pool.clone())
        .with_events(s.events.clone())
        .bind_tag(item, tag, 1)
        .unwrap();
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 1);
    let (_, state, cs, _) = last_send(&db);
    assert_eq!(state, "succeeded");
    assert_eq!(cs[0]["result"]["message_ids"][0], "1234");
    assert_eq!(cs[0]["progress"]["parts"][0]["state"], "confirmed");
    let mut c = db.pool.get().unwrap();
    let tx = c.transaction().unwrap();
    s.events
        .record_tx(
            &tx,
            Uuid::new_v4(),
            1,
            EventPayload::ItemTagsChanged(vec![item]),
        )
        .unwrap();
    tx.commit().unwrap();
    drop(c);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 1);
}

#[actix_web::test]
async fn thumbnail_event_waits_for_group_and_sends_cached_files_once() {
    let db = TestDatabase::new();
    let (s, api, jobs, _, room) = setup(&db).await;
    let items_service =
        ItemService::new(db.pool.clone(), db.config()).with_events(s.events.clone());
    let mut ids = Vec::new();
    for color in [31, 32] {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(
            400,
            400,
            image::Rgb([color, 2, 3]),
        ))
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
        ids.push(
            items_service
                .insert_with_source_url_return_id_at(
                    &bytes.into_inner(),
                    1,
                    Some(&format!("图片{color}")),
                    None,
                    1,
                    1,
                )
                .unwrap(),
        );
    }
    items_service.create_diff_group(ids[0], &ids).unwrap();
    let tag = db.insert_tag("规则");
    let mut form = subscription(room.id, tag);
    form.triggers = vec!["thumbnail_generated".into()];
    form.condition.steps = vec![TagCondition {
        thumbnail_ready: true,
        tag_ids: vec![],
        include_descendants: false,
    }];
    let sub = s.save_subscription(None, 1, form.clone()).unwrap();
    assert!(
        !s.preview(&form, ids[0]).unwrap()["matches"]
            .as_bool()
            .unwrap()
    );
    items_service
        .generate_item_derivatives(ids[0] as i32)
        .unwrap();
    drive(&db, &s, &jobs);
    assert_eq!(sends(&api), 0);
    items_service
        .generate_item_derivatives(ids[1] as i32)
        .unwrap();
    assert!(
        s.preview(&form, ids[0]).unwrap()["matches"]
            .as_bool()
            .unwrap()
    );
    // Queue both cover and member events together; the dispatcher can plan them concurrently.
    items_service.refresh_item_derivatives(ids[0]).unwrap();
    drive(&db, &s, &jobs);
    drive(&db, &s, &jobs);
    assert_eq!(sends(&api), 1);
    assert_eq!(last_send(&db).1, "succeeded");
    let conn = db.pool.get().unwrap();
    let payload: String = conn
        .query_row(
            "SELECT payload_json FROM internal_events WHERE kind='channel_send_requested' LIMIT 1",
            [],
            |r| r.get(0),
        )
        .unwrap();
    let EventPayload::ChannelSendRequested(request) = serde_json::from_str(&payload).unwrap()
    else {
        panic!("expected send request")
    };
    let media = distribution::distribution_media(&conn, ids[0]).unwrap();
    let path: String = conn
        .query_row("SELECT file_path FROM items WHERE id=?1", [ids[0]], |r| {
            r.get(0)
        })
        .unwrap();
    drop(conn);
    let expected = std::fs::read(
        db.config()
            .cache_dir()
            .join("snapshot")
            .join(std::path::Path::new(&path).with_extension("png")),
    )
    .unwrap();
    assert_eq!(s.load_media(&request, &media[0]).unwrap().bytes, expected);
    items_service.refresh_item_derivatives(ids[0]).unwrap();
    drive(&db, &s, &jobs);
    drive(&db, &s, &jobs);
    assert_eq!(sends(&api), 1);
    let conn = db.pool.get().unwrap();
    let count: i64 = conn
        .query_row(
            "SELECT count(*) FROM internal_events WHERE dedupe_key=?1",
            [format!("send:{}:{}:{}", sub.id, room.id, ids[0])],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(count, 1);
}

#[actix_web::test]
async fn approved_intake_matches_chain_and_sends_once() {
    use crate::service::intake_service::IntakeMedia;
    use sha2::{Digest, Sha256};
    let db = TestDatabase::new();
    let (s, api, jobs, _, room) = setup(&db).await;
    let tag = db.insert_tag("收集标签");
    let mut form = subscription(room.id, tag);
    form.triggers = vec!["items_imported_created".into()];
    s.save_subscription(None, 1, form).unwrap();

    let mut buffer = std::io::Cursor::new(Vec::new());
    image::DynamicImage::ImageRgb8(image::RgbImage::from_pixel(3, 3, image::Rgb([17, 23, 42])))
        .write_to(&mut buffer, image::ImageFormat::Png)
        .unwrap();
    let bytes = buffer.into_inner();
    let relative = "intake-staging/1/0/original";
    let path = db.config().cache_dir().join(relative);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, &bytes).unwrap();
    let mut media = IntakeMedia::queued(0, "https://example.invalid/image.png".into());
    media.status = "staged".into();
    media.selected = Some(true);
    media.staging_path = Some(relative.into());
    media.content_hash = Some(format!("{:x}", Sha256::digest(&bytes)));
    media.file_size = Some(bytes.len() as i64);
    let conn = db.pool.get().unwrap();
    conn.execute("INSERT INTO intakes (owner_user_id, provider, source_key, source_url, status, review_decision, media_count, media_json, import_options_json, created_at, updated_at) VALUES (1, 'pixiv', 'test', 'https://example.invalid/1', 'importing', 'approved', 1, ?1, ?2, 1, 1)", params![serde_json::to_string(&vec![media]).unwrap(), json!({"group_mode":"none","selected_tag_ids":[tag]}).to_string()]).unwrap();
    let intake_id = conn.last_insert_rowid();
    drop(conn);
    ItemService::new(db.pool.clone(), db.config())
        .with_events(s.events.clone())
        .import_approved_intake(intake_id, &[(0, path)])
        .unwrap();
    drive(&db, &s, &jobs);
    drive(&db, &s, &jobs);
    assert_eq!(sends(&api), 1);
    assert_eq!(last_send(&db).1, "succeeded");
}

#[actix_web::test]
async fn empty_chain_matches_without_allow_all_flag() {
    let db = TestDatabase::new();
    let (s, api, jobs, _, room) = setup(&db).await;
    let tag = db.insert_tag("unused");
    let mut form = subscription(room.id, tag);
    form.condition = serde_json::from_str(r#"{"steps":[]}"#).unwrap();
    s.save_subscription(None, 1, form).unwrap();
    image(&db, &s);
    drive(&db, &s, &jobs);
    drive(&db, &s, &jobs);
    assert_eq!(sends(&api), 1);
}

#[actix_web::test]
async fn two_subscriptions_same_room_do_not_dedupe_each_other() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    s.save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    s.save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let item = image(&db, &s);
    db.bind_tag(item, tag);
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 2);
}

#[actix_web::test]
async fn diff_groups_send_cover_first_albums_in_both_media_modes() {
    for mode in ["preview", "original"] {
        let db = TestDatabase::new();
        let (s, api, j, _, room) = setup(&db).await;
        let items: Vec<_> = (10..22)
            .map(|color| colored_image(&db, &s, color))
            .collect();
        // The cover need not be the lowest item ID.
        let cover = items[5];
        let item_service = ItemService::new(db.pool.clone(), db.config());
        item_service.create_diff_group(cover, &items).unwrap();
        let mut order = vec![cover];
        order.extend(items.iter().filter(|id| **id != cover));
        let mut reordered = order.clone();
        reordered[1..].reverse();
        item_service
            .reorder_diff_group(cover, &order, &reordered)
            .unwrap();
        let tag = db.insert_tag("差分");
        let mut form = subscription(room.id, tag);
        form.media_mode = mode.into();
        form.triggers = vec!["item_tags_changed".into()];
        s.save_subscription(None, 1, form.clone()).unwrap();
        // Tagging any member synchronizes tags but only the cover triggers a send.
        ItemTagService::new(db.pool.clone())
            .with_events(s.events.clone())
            .bind_tag(items[1], tag, 1)
            .unwrap();
        let preview = s.preview(&form, cover).unwrap();
        assert_eq!(preview["steps"], 2);
        assert_eq!(preview["item_ids"], serde_json::json!(reordered));
        assert_eq!(preview["item_ids"].as_array().unwrap().len(), 12);
        assert!(s.preview(&form, items[1]).is_err());
        for _ in 0..5 {
            drive(&db, &s, &j);
        }
        let (_, state, consumers, _) = last_send(&db);
        assert_eq!(state, "succeeded");
        assert_eq!(
            consumers[0]["result"]["message_ids"]
                .as_array()
                .unwrap()
                .len(),
            12
        );
        assert_eq!(
            consumers[0]["progress"]["parts"][0]["media"][0]["id"],
            cover
        );
        let calls = api.calls.lock().unwrap();
        let albums: Vec<_> = calls
            .iter()
            .filter(|(m, _)| m == "sendMediaGroup")
            .collect();
        assert_eq!(albums.len(), 2);
        assert_eq!(albums[0].1["media"].as_array().unwrap().len(), 10);
        assert_eq!(albums[1].1["media"].as_array().unwrap().len(), 2);
        assert_eq!(
            albums[0].1["media"][0]["type"],
            if mode == "original" {
                "document"
            } else {
                "photo"
            }
        );
        assert!(
            albums[0].1["media"][0]["caption"]
                .as_str()
                .unwrap()
                .contains("#差分")
        );
        assert_eq!(albums[1].1["media"][0]["caption"], "");
        drop(calls);
        assert_eq!(sends(&api), 2);
    }
}

#[actix_web::test]
async fn diff_member_only_events_do_not_trigger_distribution() {
    let db = TestDatabase::new();
    let (s, api, j, _, room) = setup(&db).await;
    let cover = image(&db, &s);
    let member = colored_image(&db, &s, 9);
    ItemService::new(db.pool.clone(), db.config())
        .create_diff_group(cover, &[cover, member])
        .unwrap();
    let tag = db.insert_tag("差分");
    db.bind_tag(cover, tag);
    db.bind_tag(member, tag);
    let mut form = subscription(room.id, tag);
    form.triggers = vec!["item_tags_changed".into()];
    s.save_subscription(None, 1, form).unwrap();
    let mut c = db.pool.get().unwrap();
    let tx = c.transaction().unwrap();
    s.events
        .record_tx(
            &tx,
            Uuid::new_v4(),
            1,
            EventPayload::ItemTagsChanged(vec![member]),
        )
        .unwrap();
    tx.commit().unwrap();
    drop(c);
    for _ in 0..3 {
        drive(&db, &s, &j);
    }
    assert_eq!(sends(&api), 0);
}

#[actix_web::test]
async fn uncertain_album_requires_explicit_retry_and_records_all_message_ids() {
    let db = TestDatabase::new();
    let (s, api, j, _, room) = setup(&db).await;
    let cover = image(&db, &s);
    let member = colored_image(&db, &s, 9);
    ItemService::new(db.pool.clone(), db.config())
        .create_diff_group(cover, &[cover, member])
        .unwrap();
    let tag = db.insert_tag("差分");
    db.bind_tag(cover, tag);
    db.bind_tag(member, tag);
    s.save_subscription(None, 1, subscription(room.id, tag))
        .unwrap();
    api.responses
        .lock()
        .unwrap()
        .push_back(Ok(json!([{"message_id":100}])));
    for _ in 0..3 {
        drive(&db, &s, &j);
    }
    let (id, state, _, version) = last_send(&db);
    assert_eq!(state, "waiting");
    assert_eq!(sends(&api), 1);
    assert!(s.event_action(&id, version, "retry").is_err());
    s.event_action(&id, version, "resolve_retry").unwrap();
    drive(&db, &s, &j);
    let (_, state, consumers, _) = last_send(&db);
    assert_eq!(state, "succeeded");
    assert_eq!(
        consumers[0]["result"]["message_ids"],
        json!(["1234", "1235"])
    );
    assert_eq!(sends(&api), 2);
}

#[actix_web::test]
async fn changed_diff_group_stops_remaining_album_batches() {
    let db = TestDatabase::new();
    let (s, api, j, _, room) = setup(&db).await;
    let items: Vec<_> = (10..22)
        .map(|color| colored_image(&db, &s, color))
        .collect();
    let cover = items[0];
    ItemService::new(db.pool.clone(), db.config())
        .create_diff_group(cover, &items)
        .unwrap();
    let tag = db.insert_tag("差分");
    db.bind_tag(cover, tag);
    s.save_subscription(None, 1, subscription(room.id, tag))
        .unwrap();
    let pool = db.pool.clone();
    let removed = items[11];
    *api.after_send.lock().unwrap() = Some(Box::new(move || {
        pool.get()
            .unwrap()
            .execute("UPDATE items SET deleted_at=1 WHERE id=?1", [removed])
            .unwrap();
    }));
    for _ in 0..4 {
        drive(&db, &s, &j);
    }
    assert_eq!(sends(&api), 1);
    let (_, status, consumers, _) = last_send(&db);
    assert_eq!(status, "skipped");
    assert_eq!(consumers[0]["result"]["reason"], "diff_group_changed");
}

#[actix_web::test]
async fn oversized_render_does_not_rollback_other_subscriptions() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    let before = s
        .save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let mut invalid = subscription(r.id, tag);
    invalid.template = "{{name}}".repeat(1000);
    s.save_subscription(None, 1, invalid.clone()).unwrap();
    let after = s
        .save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let item = image(&db, &s);
    db.bind_tag(item, tag);
    db.pool
        .get()
        .unwrap()
        .execute(
            "UPDATE items SET name=?1 WHERE id=?2",
            params!["a".repeat(20), item],
        )
        .unwrap();
    assert!(matches!(
        s.preview(&invalid, item),
        Err(KError::BadRequest(_))
    ));
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 2);
    let c = db.pool.get().unwrap();
    let (status, consumers): (String, String) = c
        .query_row(
            "SELECT status,consumers_json FROM internal_events WHERE kind='items_imported'",
            [],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, "succeeded");
    let consumers: Value = serde_json::from_str(&consumers).unwrap();
    assert_eq!(consumers[0]["result"]["render_failed"], 1);
    assert_eq!(consumers[0]["result"]["created"], 2);
    for subscription_id in [before.id, after.id] {
        let status: String = c
            .query_row(
                "SELECT status FROM internal_events WHERE dedupe_key=?1",
                [format!("send:{}:{}:{}", subscription_id, r.id, item)],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(status, "succeeded");
    }
}

#[actix_web::test]
async fn undo_before_hook_prevents_send() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    s.save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let item = image(&db, &s);
    let tags = ItemTagService::new(db.pool.clone()).with_events(s.events.clone());
    tags.bind_tag(item, tag, 1).unwrap();
    tags.sync_tags_for_items(&[item], &[], 1, true).unwrap();
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 0);
}

#[actix_web::test]
async fn all_commands_require_current_bot_admin_and_reply_requires_no_room() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    s.delete("rooms", r.id, r.version).unwrap();
    queue_command(&db, &s, command(&s, Some("99"), "1"));
    queue_command(&db, &s, command(&s, None, "2"));
    queue_command(&db, &s, command(&s, Some("42"), "3"));
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 1);
    let call = api
        .calls
        .lock()
        .unwrap()
        .iter()
        .find(|(m, _)| m == "sendMessage")
        .cloned()
        .unwrap();
    assert!(call.1["text"].as_str().unwrap().contains("-10001"));
    let events = s.event_records(&Query::default()).unwrap();
    assert!(events.items.iter().any(|v| v["error"] == "not_authorized"));
}

#[actix_web::test]
async fn revoked_admin_prevents_already_queued_reply() {
    let db = TestDatabase::new();
    let (s, api, j, ch, _) = setup(&db).await;
    let cmd = command(&s, Some("42"), "1");
    let request = SendRequest {
        channel_id: ch.id,
        room_id: None,
        subscription_id: None,
        revision: None,
        item_id: None,
        item_hash: None,
        chat_id: cmd.chat_id,
        thread_id: String::new(),
        text: "secret id".into(),
        media_mode: "text".into(),
        purpose: "reply".into(),
        sender_user_id: cmd.sender_user_id,
    };
    let mut c = db.pool.get().unwrap();
    let tx = c.transaction().unwrap();
    s.events
        .enqueue_tx(
            &tx,
            Uuid::new_v4(),
            1,
            EventPayload::ChannelSendRequested(request),
            EventOptions {
                trigger_at: Some(now_ms()),
                ..Default::default()
            },
        )
        .unwrap();
    tx.commit().unwrap();
    drop(c);
    s.save_channel(
        Some(ch.id),
        1,
        ChannelForm {
            name: ch.name,
            token: None,
            enabled: true,
            admin_user_ids: vec![],
            expected_version: Some(ch.version),
        },
    )
    .await
    .unwrap();
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 0);
    assert_eq!(last_send(&db).1, "skipped");
}

#[actix_web::test]
async fn unknown_result_suspends_and_only_explicit_retry_resends() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    api.responses.lock().unwrap().push_back(Err(ApiError {
        code: "response_lost",
        retry_after: None,
        unknown: true,
    }));
    s.test_room(r.id, 1, "request1").unwrap();
    drive(&db, &s, &j);
    let (id, status, _, version) = last_send(&db);
    assert_eq!(status, "waiting");
    assert!(s.event_action(&id, version, "retry").is_err());
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 1);
    s.event_action(&id, version, "resolve_retry").unwrap();
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 2);
    assert_eq!(last_send(&db).1, "succeeded");
}

#[actix_web::test]
async fn resolving_unknown_step_continues_remaining_messages() {
    let db = TestDatabase::new();
    let (s, api, j, ch, _) = setup(&db).await;
    let request = SendRequest {
        channel_id: ch.id,
        room_id: None,
        subscription_id: None,
        revision: None,
        item_id: None,
        item_hash: None,
        chat_id: "-10001".into(),
        thread_id: String::new(),
        text: "a".repeat(4500),
        media_mode: "text".into(),
        purpose: "reply".into(),
        sender_user_id: Some("42".into()),
    };
    let mut c = db.pool.get().unwrap();
    let tx = c.transaction().unwrap();
    s.events
        .enqueue_tx(
            &tx,
            Uuid::new_v4(),
            1,
            EventPayload::ChannelSendRequested(request),
            EventOptions {
                trigger_at: Some(now_ms()),
                ..Default::default()
            },
        )
        .unwrap();
    tx.commit().unwrap();
    drop(c);
    api.responses.lock().unwrap().push_back(Err(ApiError {
        code: "response_lost",
        retry_after: None,
        unknown: true,
    }));
    drive(&db, &s, &j);
    let (id, status, _, version) = last_send(&db);
    assert_eq!(status, "waiting");
    s.event_action(&id, version, "resolve_sent").unwrap();
    let (_, status, cs, _) = last_send(&db);
    assert_eq!(status, "retrying");
    assert_eq!(cs[0]["progress"]["index"], 1);
    assert_eq!(cs[0]["progress"]["parts"][0]["state"], "confirmed");
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 2);
    assert_eq!(last_send(&db).1, "succeeded");
    let calls = api.calls.lock().unwrap();
    let messages: Vec<_> = calls
        .iter()
        .filter(|(method, _)| method == "sendMessage")
        .collect();
    assert_eq!(messages[0].1["text"].as_str().unwrap().len(), 4000);
    assert_eq!(messages[1].1["text"].as_str().unwrap().len(), 500);
}

#[actix_web::test]
async fn resolving_unknown_after_cancel_keeps_event_cancelled() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    api.responses.lock().unwrap().push_back(Err(ApiError {
        code: "response_lost",
        retry_after: None,
        unknown: true,
    }));
    s.test_room(r.id, 1, "cancel-unknown").unwrap();
    drive(&db, &s, &j);
    let (id, _, _, version) = last_send(&db);
    s.event_action(&id, version, "cancel").unwrap();
    let (_, status, _, version) = last_send(&db);
    assert_eq!(status, "waiting");
    s.event_action(&id, version, "resolve_sent").unwrap();
    assert_eq!(last_send(&db).1, "skipped");
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 1);
}

#[actix_web::test]
async fn rate_limit_deferral_does_not_use_fault_budget() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    api.responses.lock().unwrap().push_back(Err(ApiError {
        code: "rate_limited",
        retry_after: Some(30),
        unknown: false,
    }));
    s.test_room(r.id, 1, "request1").unwrap();
    drive(&db, &s, &j);
    let (_, status, cs, _) = last_send(&db);
    assert_eq!(status, "retrying");
    assert_eq!(cs[0]["fault_retry_count"], 0);
    assert_eq!(cs[0]["last_error_code"], "rate_limited");
    assert_eq!(cs[0]["result"]["retry_after_seconds"], 30);
    let c = db.pool.get().unwrap();
    let (due, interval, _) = pacing::state(&c, r.channel_id, &r.external_id).unwrap();
    assert!(due >= now_ms() + 29_000);
    assert_eq!(interval, 8000);
    drop(c);
    drive(&db, &s, &j);
    assert_eq!(last_send(&db).1, "succeeded");
}

#[actix_web::test]
async fn same_chat_pacing_defers_other_rooms_and_reply_without_fault_retries() {
    let db = TestDatabase::new();
    let (s, api, j, ch, room) = setup(&db).await;
    s.test_room(room.id, 1, "pacing-first").unwrap();
    crate::events::tests::run_due(&db, &s.events, &j);
    assert_eq!(sends(&api), 1);
    let cmd = command(&s, Some("42"), "pacing-reply");
    // Route a reply to the same chat even though it has no room ID.
    let mut cmd = cmd;
    cmd.chat_id = room.external_id.clone();
    queue_command(&db, &s, cmd);
    let topic = s
        .save_room(
            None,
            RoomForm {
                channel_id: ch.id,
                kind: "topic".into(),
                external_id: room.external_id.clone(),
                sub_id: "42".into(),
                name: "话题".into(),
                enabled: true,
                expected_version: None,
            },
        )
        .unwrap();
    s.test_room(topic.id, 1, "pacing-second").unwrap();
    crate::events::tests::run_due(&db, &s.events, &j);
    assert_eq!(sends(&api), 1);
    let c = db.pool.get().unwrap();
    let count: i64 = c.query_row("SELECT COUNT(*) FROM internal_events WHERE kind='channel_send_requested' AND last_error_code='send_pacing' AND retry_count=0", [], |r| r.get(0)).unwrap();
    assert!(count >= 1);
    assert!(pacing::state(&c, ch.id, &room.external_id).unwrap().0 > now_ms());
    drop(c);
    let page = s
        .event_records(&Query {
            channel_id: Some(ch.id),
            status: Some("succeeded".into()),
            ..Default::default()
        })
        .unwrap();
    assert!(page.queued_sends.unwrap() >= 1);
}

#[actix_web::test]
async fn dispatch_job_pacing_configuration_drives_send_budget() {
    let db = TestDatabase::new();
    let (s, _, j, ch, room) = setup(&db).await;
    let mut cfg = j
        .get(crate::events::JOB_ID)
        .unwrap()
        .unwrap()
        .execution_config;
    cfg["telegram_pacing"]["chat_interval_ms"] = json!(7000);
    j.set_execution_config(crate::events::JOB_ID, cfg).unwrap();
    let start = now_ms();
    s.test_room(room.id, 1, "custom-job-pacing").unwrap();
    crate::events::tests::run_due(&db, &s.events, &j);
    let c = db.pool.get().unwrap();
    let (next, interval, _) = pacing::state(&c, ch.id, &room.external_id).unwrap();
    assert_eq!(interval, 7000);
    assert!(next >= start + 7000);
}

#[actix_web::test]
async fn poll_update_and_cursor_are_atomic_and_fenced() {
    let db = TestDatabase::new();
    let (s, _, j, ch, _) = setup(&db).await;
    s.update_channel_state(ch.id, |v| {
        v.receiver_owner = Some("owner".into());
        v.generation = 2;
    })
    .unwrap();
    let update = json!({"update_id":8,"message":{"from":{"id":42,"is_bot":false},"chat":{"id":-10001,"type":"supergroup"},"date":chrono::Utc::now().timestamp(),"text":"/id@picfolio_test_bot"}});
    assert!(
        s.persist_updates(ch.id, "stale", 2, &[update.clone()])
            .is_err()
    );
    db.pool.get().unwrap().execute_batch("CREATE TRIGGER fail_event BEFORE INSERT ON internal_events BEGIN SELECT RAISE(ABORT,'test'); END;").unwrap();
    assert!(
        s.persist_updates(ch.id, "owner", 2, &[update.clone()])
            .is_err()
    );
    assert_eq!(s.channel(ch.id).unwrap().state.offset, 0);
    db.pool
        .get()
        .unwrap()
        .execute_batch("DROP TRIGGER fail_event")
        .unwrap();
    s.persist_updates(ch.id, "owner", 2, &[update.clone()])
        .unwrap();
    s.persist_updates(ch.id, "owner", 2, &[update]).unwrap();
    assert_eq!(s.channel(ch.id).unwrap().state.offset, 9);
    assert_eq!(s.event_records(&Query::default()).unwrap().total, 1);
    drive(&db, &s, &j);
}

#[actix_web::test]
async fn template_validation_descendants_and_preview_are_read_only() {
    let db = TestDatabase::new();
    let (s, api, _, _, r) = setup(&db).await;
    let parent = db.insert_tag("动物");
    let child = db.insert_tag("猫");
    db.pool
        .get()
        .unwrap()
        .execute(
            "UPDATE tags SET parent_id=?1 WHERE id=?2",
            params![parent, child],
        )
        .unwrap();
    let item = image(&db, &s);
    db.bind_tag(item, child);
    let extra = db.insert_tag("风景");
    db.bind_tag(item, extra);
    let mut form = subscription(r.id, parent);
    assert!(
        !s.preview(&form, item).unwrap()["matches"]
            .as_bool()
            .unwrap()
    );
    form.condition.steps[0].include_descendants = true;
    assert!(
        s.preview(&form, item).unwrap()["matches"]
            .as_bool()
            .unwrap()
    );
    assert!(
        s.preview(&form, item).unwrap()["text"]
            .as_str()
            .unwrap()
            .contains("#猫 #风景")
    );
    let missing = db.insert_tag("未绑定");
    form.condition.steps[0].tag_ids.push(missing);
    assert!(
        s.preview(&form, item).unwrap()["matches"]
            .as_bool()
            .unwrap()
    );
    form.condition.steps.push(TagCondition {
        tag_ids: vec![missing],
        include_descendants: false,
        thumbnail_ready: false,
    });
    assert!(
        !s.preview(&form, item).unwrap()["matches"]
            .as_bool()
            .unwrap()
    );
    form.condition.steps[1].tag_ids.push(extra);
    assert!(
        s.preview(&form, item).unwrap()["matches"]
            .as_bool()
            .unwrap()
    );
    assert_eq!(sends(&api), 0);
    form.template = "{{execute}}".into();
    assert!(s.save_subscription(None, 1, form).is_err());
    assert!(validate_template("{{name").is_err());
}

#[actix_web::test]
async fn legacy_conditions_fail_closed_until_edited() {
    let db = TestDatabase::new();
    let (s, _, _, _, room) = setup(&db).await;
    let tag = db.insert_tag("legacy");
    let item = image(&db, &s);
    db.bind_tag(item, tag);
    let sub = s
        .save_subscription(None, 1, subscription(room.id, tag))
        .unwrap();
    db.pool.get().unwrap().execute(
        "UPDATE channel_subscriptions SET condition_json=?1 WHERE id=?2",
        params![r#"{"all_tag_ids":[1],"any_tag_ids":[],"none_tag_ids":[],"include_descendants":false,"allow_all":false}"#, sub.id],
    ).unwrap();
    let old = s.subscription(sub.id).unwrap();
    assert!(old.invalid_reason.is_some());
    assert!(
        distribution::matches(
            &db.pool.get().unwrap(),
            item,
            &old.condition,
            &s.core.config
        )
        .is_err()
    );
}

#[actix_web::test]
async fn channel_http_requires_admin() {
    use crate::{
        handlers::{
            channel,
            session::{AuthedUser, Session},
        },
        service::user_service::UserRole,
    };
    let db = TestDatabase::new();
    let (s, _, _, _, _) = setup(&db).await;
    let user = AuthedUser(Arc::new(Session {
        id: 2,
        username: "reader".into(),
        role: UserRole::USER,
    }));
    assert!(matches!(
        channel::channels(
            actix_web::web::Data::new(s.clone()),
            user,
            actix_web::web::Query(Query::default())
        )
        .await,
        Err(KError::Forbidden)
    ));
    let user = AuthedUser(Arc::new(Session {
        id: 2,
        username: "reader".into(),
        role: UserRole::USER,
    }));
    assert!(matches!(
        channel::clear_completed_events(
            actix_web::web::Data::new(s),
            user,
            actix_web::web::Query(Query::default())
        )
        .await,
        Err(KError::Forbidden)
    ));
}

#[test]
fn command_normalization_does_not_trust_group_anonymous_or_other_bots() {
    use super::telegram_receiver::normalize;
    let mut u = json!({"update_id":1,"message":{"from":{"id":42,"is_bot":false},"chat":{"id":-10,"type":"supergroup"},"text":"/id@picfolio_test_bot"}});
    let Some(EventPayload::ChannelCommandReceived(c)) = normalize(1, "picfolio_test_bot", &u)
    else {
        panic!()
    };
    assert!(c.directed);
    u["message"]["sender_chat"] = json!({"id":-10});
    let Some(EventPayload::ChannelCommandReceived(c)) = normalize(1, "picfolio_test_bot", &u)
    else {
        panic!()
    };
    assert!(c.sender_user_id.is_none());
    u["message"]["from"]["is_bot"] = json!(true);
    assert!(normalize(1, "picfolio_test_bot", &u).is_none());
}

#[actix_web::test]
async fn confirmed_picture_step_is_not_resent_when_text_retries() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    let mut form = subscription(r.id, tag);
    form.template = "长消息内容 ".repeat(300);
    s.save_subscription(None, 1, form).unwrap();
    api.responses.lock().unwrap().extend([
        Ok(json!({"message_id":100})),
        Err(ApiError::local("connection_failed")),
        Ok(json!({"message_id":101})),
    ]);
    let item = image(&db, &s);
    db.bind_tag(item, tag);
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    let calls = api.calls.lock().unwrap();
    assert_eq!(calls.iter().filter(|(m, _)| m == "sendDocument").count(), 1);
    assert_eq!(calls.iter().filter(|(m, _)| m == "sendMessage").count(), 2);
    drop(calls);
    assert_eq!(last_send(&db).1, "succeeded");
    assert_eq!(
        last_send(&db).2[0]["result"]["message_ids"],
        json!(["100", "101"])
    );
}

#[actix_web::test]
async fn retained_event_archival_keeps_dedupe_and_message_evidence() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    s.save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    let item = image(&db, &s);
    db.bind_tag(item, tag);
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 1);
    db.pool
        .get()
        .unwrap()
        .execute(
            "UPDATE internal_events SET finished_at=0 WHERE kind='channel_send_requested'",
            [],
        )
        .unwrap();
    drive(&db, &s, &j);
    let c = db.pool.get().unwrap();
    let (key,archived,text):(String,bool,String)=c.query_row("SELECT dedupe_key,json_extract(payload_json,'$.ChannelSendRequested.archived'),json_extract(payload_json,'$.ChannelSendRequested.text') FROM internal_events WHERE kind='channel_send_requested'",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?))).unwrap();

    assert!(!key.is_empty());
    assert!(archived);
    assert!(text.is_empty());
    drop(c);
    let event = s
        .event_records(&Query::default())
        .unwrap()
        .items
        .into_iter()
        .find(|e| e["kind"] == "channel_send_requested")
        .unwrap();
    assert_eq!(
        event["consumers"][0]["result"]["message_ids"],
        json!(["1234"])
    );
    assert!(
        !event["allowed_operations"]
            .as_array()
            .unwrap()
            .contains(&json!("retry"))
    );
}

#[actix_web::test]
async fn clear_completed_history_preserves_send_evidence_and_unfinished_records() {
    let db = TestDatabase::new();
    let (s, api, j, ch, room) = setup(&db).await;
    let tag = db.insert_tag("clear-test");
    s.save_subscription(None, 1, subscription(room.id, tag))
        .unwrap();
    let item = image(&db, &s);
    db.bind_tag(item, tag);
    drive(&db, &s, &j);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 1);
    queue_command(&db, &s, command(&s, Some("42"), "pending"));
    let mut other_channel = command(&s, Some("42"), "other-channel");
    other_channel.channel_id = ch.id + 100;
    queue_command(&db, &s, other_channel);
    db.pool.get().unwrap().execute("UPDATE internal_events SET status='succeeded' WHERE json_extract(payload_json,'$.ChannelCommandReceived.update_id')='other-channel'", []).unwrap();
    queue_command(&db, &s, command(&s, Some("42"), "uncertain"));
    db.pool.get().unwrap().execute(
        r#"UPDATE internal_events SET status='skipped',last_error_code='unknown',consumers_json=json_set(consumers_json,'$[0].progress',json('{"parts":[{"state":"unknown"}]}')) WHERE json_extract(payload_json,'$.ChannelCommandReceived.update_id')='uncertain'"#, [],
    ).unwrap();
    let before = s.event_records(&Query::default()).unwrap();
    assert!(before.items.iter().any(|e| e["status"] == "pending"));
    let q = Query {
        channel_id: Some(ch.id),
        ..Default::default()
    };
    assert!(s.clear_completed_events(&q).unwrap() > 0);
    let visible = s.event_records(&q).unwrap();
    assert!(visible.items.iter().any(|e| e["status"] == "pending"));
    assert!(
        visible
            .items
            .iter()
            .any(|e| e["display_status"] == "unknown")
    );
    assert_eq!(visible.items.len(), 2);
    assert_eq!(s.clear_completed_events(&q).unwrap(), 0);
    assert_eq!(
        s.event_records(&Query {
            channel_id: Some(ch.id + 100),
            ..Default::default()
        })
        .unwrap()
        .total,
        1
    );
    let c = db.pool.get().unwrap();
    let (key, hidden, consumers): (String, Option<i64>, String) = c.query_row(
        "SELECT dedupe_key,history_hidden_at,consumers_json FROM internal_events WHERE kind='channel_send_requested'", [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    ).unwrap();
    assert!(!key.is_empty());
    assert!(hidden.is_some());
    assert!(consumers.contains("1234"));
}

#[actix_web::test]
async fn expired_unknown_result_stays_waiting_without_due_spin() {
    let db = TestDatabase::new();
    let (s, api, j, _, r) = setup(&db).await;
    api.responses.lock().unwrap().push_back(Err(ApiError {
        code: "response_lost",
        retry_after: None,
        unknown: true,
    }));
    s.test_room(r.id, 1, "unknown-expired").unwrap();
    drive(&db, &s, &j);
    let (id, _, _, _) = last_send(&db);
    db.pool
        .get()
        .unwrap()
        .execute(
            "UPDATE internal_events SET expires_at=1,next_attempt_at=1 WHERE id=?1",
            [&id],
        )
        .unwrap();
    drive(&db, &s, &j);
    let c = db.pool.get().unwrap();
    let (status, next): (String, Option<i64>) = c
        .query_row(
            "SELECT status,next_attempt_at FROM internal_events WHERE id=?1",
            [id],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap();
    assert_eq!(status, "waiting");
    assert_eq!(next, None);
    assert_eq!(sends(&api), 1);
}

#[actix_web::test]
async fn readding_deleted_bot_reuses_identity_without_reenabling_children() {
    let db = TestDatabase::new();
    let (s, _, _, ch, r) = setup(&db).await;
    let tag = db.insert_tag("风景");
    let sub = s
        .save_subscription(None, 1, subscription(r.id, tag))
        .unwrap();
    s.delete("connections", ch.id, ch.version).unwrap();
    let restored = s
        .save_channel(
            None,
            1,
            ChannelForm {
                name: "恢复Bot".into(),
                token: Some("1001:abcdefghijklmnopqrstuv".into()),
                enabled: true,
                admin_user_ids: vec!["42".into()],
                expected_version: None,
            },
        )
        .await
        .unwrap();
    assert_eq!(restored.id, ch.id);
    assert!(!s.room(r.id).unwrap().enabled);
    assert!(!s.subscription(sub.id).unwrap().enabled);
}

#[actix_web::test]
async fn admin_authority_does_not_cross_bot_instances() {
    let db = TestDatabase::new();
    let (s, api, j, _, _) = setup(&db).await;
    let second = s
        .save_channel(
            None,
            1,
            ChannelForm {
                name: "第二个Bot".into(),
                token: Some("1002:abcdefghijklmnopqrstuv".into()),
                enabled: true,
                admin_user_ids: vec![],
                expected_version: None,
            },
        )
        .await
        .unwrap();
    let mut cmd = command(&s, Some("42"), "second");
    cmd.channel_id = second.id;
    queue_command(&db, &s, cmd);
    drive(&db, &s, &j);
    assert_eq!(sends(&api), 0);
    assert!(
        s.event_records(&Query::default())
            .unwrap()
            .items
            .iter()
            .any(|e| e["error"] == "not_authorized")
    );
}

#[actix_web::test]
async fn verification_revokes_stale_success_when_bot_media_permissions_are_removed() {
    let db = TestDatabase::new();
    let (service, api, _, _, room) = setup(&db).await;
    assert!(room.state.verified);
    *api.member.lock().unwrap() = Some(
        json!({"status":"restricted", "can_send_messages":true,"can_send_photos":false,"can_send_documents":true}),
    );
    assert!(service.verify_room(room.id).await.is_err());
    let current = service.room(room.id).unwrap();
    assert!(!current.state.verified);
    assert_eq!(current.state.health, "blocked");
    *api.member.lock().unwrap() = Some(
        json!({"status":"restricted", "can_send_messages":true,"can_send_photos":true,"can_send_documents":true}),
    );
    assert!(service.verify_room(room.id).await.unwrap().state.verified);
}
