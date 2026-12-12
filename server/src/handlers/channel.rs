use crate::{
    channels::{ChannelForm, ChannelService, Query, RoomForm, SubscriptionForm},
    common::response::{KError, Success},
    handlers::session::AuthedUser,
    service::user_service::UserRole,
};
use actix_web::{Responder, web};
use serde::Deserialize;
fn admin(u: &AuthedUser) -> Result<i32, KError> {
    if u.0.role < UserRole::ADMIN {
        Err(KError::Forbidden)
    } else {
        Ok(u.0.id)
    }
}
#[derive(Deserialize)]
pub struct Version {
    pub expected_version: i64,
}
#[derive(Deserialize)]
pub struct Key {
    pub request_id: String,
}
#[derive(Deserialize)]
pub struct Preview {
    pub subscription: SubscriptionForm,
    pub item_id: i64,
    pub subscription_id: Option<i64>,
}
#[derive(Deserialize)]
pub struct Action {
    pub expected_version: i64,
    #[serde(default)]
    pub confirm: bool,
}
pub async fn providers(u: AuthedUser) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(
        serde_json::json!([{"key":"telegram","name":"Telegram","room_kinds":["private","group","channel","topic"],"media_modes":["preview","original"],"commands":["/help","/id"]}]),
    )
}
pub async fn channels(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    q: web::Query<Query>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.list_channels(&q)?)
}
pub async fn get_channel(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.channel(*id)?)
}
pub async fn create_channel(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    f: web::Json<ChannelForm>,
) -> Result<impl Responder, KError> {
    Success::json(s.save_channel(None, admin(&u)?, f.into_inner()).await?)
}
pub async fn update_channel(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
    f: web::Json<ChannelForm>,
) -> Result<impl Responder, KError> {
    Success::json(
        s.save_channel(Some(*id), admin(&u)?, f.into_inner())
            .await?,
    )
}
pub async fn check_channel(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.check(*id, false).await?)
}
pub async fn takeover(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.check(*id, true).await?)
}
pub async fn rooms(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    q: web::Query<Query>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.list_rooms(&q)?)
}
pub async fn get_room(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.room(*id)?)
}
pub async fn create_room(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    f: web::Json<RoomForm>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.create_room(f.into_inner()).await?)
}
pub async fn update_room(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
    f: web::Json<RoomForm>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.save_room(Some(*id), f.into_inner())?)
}
pub async fn verify_room(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.verify_room(*id).await?)
}
pub async fn test_room(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
    f: web::Json<Key>,
) -> Result<impl Responder, KError> {
    s.test_room(*id, admin(&u)?, &f.request_id)?;
    Ok(Success::empty())
}
pub async fn subscriptions(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    q: web::Query<Query>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.list_subscriptions(&q)?)
}
pub async fn get_subscription(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.subscription(*id)?)
}
pub async fn create_subscription(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    f: web::Json<SubscriptionForm>,
) -> Result<impl Responder, KError> {
    Success::json(s.save_subscription(None, admin(&u)?, f.into_inner())?)
}
pub async fn update_subscription(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    id: web::Path<i64>,
    f: web::Json<SubscriptionForm>,
) -> Result<impl Responder, KError> {
    Success::json(s.save_subscription(Some(*id), admin(&u)?, f.into_inner())?)
}
pub async fn preview(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    f: web::Json<Preview>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.preview_for(&f.subscription, f.item_id, f.subscription_id)?)
}
pub async fn events(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    q: web::Query<Query>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(s.event_records(&q)?)
}
pub async fn clear_completed_events(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    q: web::Query<Query>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    Success::json(serde_json::json!({"cleared": s.clear_completed_events(&q)?}))
}
pub async fn event_action(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    path: web::Path<(String, String)>,
    f: web::Json<Action>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    let (id, action) = path.into_inner();
    if action.starts_with("resolve_") && !f.confirm {
        return Err(KError::BadRequest("需要明确确认发送结果处理方式".into()));
    }
    s.event_action(&id, f.expected_version, &action)?;
    Ok(Success::empty())
}
pub async fn delete(
    s: web::Data<ChannelService>,
    u: AuthedUser,
    path: web::Path<(String, i64)>,
    q: web::Query<Version>,
) -> Result<impl Responder, KError> {
    admin(&u)?;
    let (kind, id) = path.into_inner();
    s.delete(&kind, id, q.expected_version)?;
    Ok(Success::empty())
}
pub fn routes(cfg: &mut web::ServiceConfig) {
    cfg.service(
        web::scope("/channel")
            .route("/providers", web::get().to(providers))
            .route("/connections", web::get().to(channels))
            .route("/connections", web::post().to(create_channel))
            .route("/connections/{id}", web::get().to(get_channel))
            .route("/connections/{id}", web::put().to(update_channel))
            .route("/connections/{id}/check", web::post().to(check_channel))
            .route("/connections/{id}/takeover", web::post().to(takeover))
            .route("/rooms", web::get().to(rooms))
            .route("/rooms", web::post().to(create_room))
            .route("/rooms/{id}", web::get().to(get_room))
            .route("/rooms/{id}", web::put().to(update_room))
            .route("/rooms/{id}/verify", web::post().to(verify_room))
            .route("/rooms/{id}/test", web::post().to(test_room))
            .route("/subscriptions", web::get().to(subscriptions))
            .route("/subscriptions", web::post().to(create_subscription))
            .route("/subscriptions/{id}", web::get().to(get_subscription))
            .route("/subscriptions/{id}", web::put().to(update_subscription))
            .route("/preview", web::post().to(preview))
            .route("/events", web::get().to(events))
            .route("/events/clear", web::post().to(clear_completed_events))
            .route("/events/{id}/{action}", web::post().to(event_action))
            .route("/{kind}/{id}", web::delete().to(delete)),
    );
}
