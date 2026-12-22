use crate::common::file_type::{FileKind, FileType};
use crate::common::permission::AllowedAction;
use crate::common::response::{KError, Success};
use crate::handlers::session::AuthedUser;
use crate::service::item_service::{
    DeletedItem, DiffGroupMember, Item, ItemService, OrderByTime, SourceUrl,
};
use crate::service::item_tag_service::ItemTagService;
use crate::service::user_service::UserRole;
use actix_files::NamedFile;
use actix_web::http::header::{ContentDisposition, DispositionParam, DispositionType};
use actix_web::{HttpRequest, Responder, web};
use serde::{Deserialize, Serialize};

#[derive(Deserialize)]
pub struct GetItemsQuery {
    page: Option<i32>,
    page_size: Option<i32>,
    order: Option<String>,   // "asc" or "desc"
    file_type: Option<i32>,  // file type code
    file_kind: Option<i32>,  // file kind code
    tag_ids: Option<String>, // comma-separated tag ids, e.g. "1,2,3"
    start_time: Option<i64>, // 开始时间戳
    end_time: Option<i64>,   // 结束时间戳
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DailyAddedRequest {
    pub boundaries: Vec<i64>,
}

pub async fn daily_added_counts(
    service: web::Data<ItemService>,
    form: web::Json<DailyAddedRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }
    Success::json(service.daily_added_counts(&form.boundaries)?)
}

#[derive(Deserialize)]
pub struct UpdateItemNameRequest {
    pub name: String,
}

#[derive(Deserialize)]
pub struct UpdateItemSourceUrlRequest {
    pub source_url: Vec<SourceUrl>,
}

#[derive(Deserialize)]
pub struct CreateDiffGroupRequest {
    pub cover_item_id: i64,
    pub item_ids: Vec<i64>,
}

#[derive(Deserialize)]
pub struct AssignDiffCoverRequest {
    pub diff_cover_id: i64,
}

#[derive(Deserialize)]
pub struct BatchBindItemTagRequest {
    pub item_ids: Vec<i64>,
    pub final_tag_ids: Vec<i64>,
}

#[derive(Deserialize)]
pub struct BatchGetItemTagsRequest {
    pub item_ids: Vec<i64>,
}

#[derive(Deserialize)]
pub struct ChangeDiffGroupCoverRequest {
    pub new_cover_item_id: i64,
}

/// 上传单个文件请求处理
pub async fn create_item(
    item_service: web::Data<ItemService>,
    body: web::Bytes,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    item_service.insert_from_bytes(&body.to_vec(), current.0.id)?;

    Success::empty()
}

/// 分页获取项目列表请求处理
pub async fn get_items_paginated(
    item_service: web::Data<ItemService>,
    query: web::Query<GetItemsQuery>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    // 检查用户权限，至少为 VISITOR 才能查看
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }

    let page = query.page.unwrap_or(1).max(1);
    let page_size = query.page_size.unwrap_or(10).max(1).min(100); // 限制每页最大数量
    let order_by_time = match query.order.as_deref() {
        Some("asc") => OrderByTime::Asc,
        _ => OrderByTime::Desc, // 默认降序
    };

    let file_type_filter = match query.file_type {
        Some(code) => {
            // 验证文件类型码是否有效
            if code >= 0 {
                Some(FileType::from_code(code))
            } else {
                None
            }
        }
        None => None,
    };

    let file_kind_filter = match query.file_kind {
        Some(code) => {
            // 验证文件种类码是否有效
            if code >= 0 {
                Some(FileKind::from_code(code))
            } else {
                None
            }
        }
        None => None,
    };

    let tag_ids_filter = match query.tag_ids.as_deref() {
        Some(raw) => {
            let mut ids = Vec::new();
            for part in raw.split(',') {
                let trimmed = part.trim();
                if trimmed.is_empty() {
                    continue;
                }
                let id = trimmed
                    .parse::<i64>()
                    .map_err(|_| KError::BadRequest("Invalid tag_ids format".into()))?;
                if id > 0 {
                    ids.push(id);
                }
            }

            if ids.is_empty() { None } else { Some(ids) }
        }
        None => None,
    };

    let items = item_service.get_items_paginated(
        page,
        page_size,
        order_by_time,
        file_type_filter,
        file_kind_filter,
        tag_ids_filter,
        query.start_time,
        query.end_time,
    )?;

    let items = items
        .into_iter()
        .map(|item| ItemListView::from_item(item, &current))
        .collect::<Vec<_>>();

    Success::json(items)
}

/// 获取单个项目文件流（测试接口）
pub async fn get_item_detail_file(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i32>,
    current: AuthedUser,
) -> Result<NamedFile, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }

    let full_path = item_service.get_item_detail_file(item_id.into_inner())?;
    Ok(NamedFile::open(full_path)?)
}

pub async fn download_item_original_file(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i32>,
    current: AuthedUser,
) -> Result<NamedFile, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }

    let full_path = item_service.get_item_original_file(item_id.into_inner())?;
    let file_name = full_path
        .file_name()
        .and_then(|value| value.to_str())
        .ok_or_else(|| KError::InternalServerError("Invalid source file name".into()))?
        .to_string();

    let named_file = NamedFile::open(full_path)?.set_content_disposition(ContentDisposition {
        disposition: DispositionType::Attachment,
        parameters: vec![DispositionParam::Filename(file_name)],
    });
    Ok(named_file)
}

pub async fn get_item_by_id(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }

    let item = item_service.get_item_by_id(item_id.into_inner())?;
    let diff_items = item_service.get_diff_group_items(item.id)?;
    let view = ItemDetailView::from_item(item, diff_items, &current);
    Success::json(view)
}

pub async fn update_item_name(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    form: web::Json<UpdateItemNameRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    let name = form.name.trim();
    if name.is_empty() {
        return Err(KError::BadRequest("Item name is required".into()));
    }

    item_service.update_item_name(item_id.into_inner(), name)?;
    Success::empty()
}

pub async fn update_item_source_url(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    form: web::Json<UpdateItemSourceUrlRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    for url in &form.source_url {
        if url.url.trim().is_empty() {
            return Err(KError::BadRequest("Source url is required".into()));
        }
    }

    item_service.update_item_source_url(item_id.into_inner(), Some(&form.source_url))?;
    Success::empty()
}

#[derive(Deserialize, Default)]
pub struct SimilarityGuard {
    similarity_revision: Option<i64>,
}

pub async fn delete_item(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    guard: web::Query<SimilarityGuard>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    item_service.soft_delete_checked(
        item_id.into_inner(),
        Some(current.0.id),
        guard.similarity_revision,
    )?;
    Success::empty()
}

#[derive(Debug, Serialize)]
pub struct DeletedItemView {
    pub item: ItemListView,
    pub deleted_at: i64,
    pub deleted_by: Option<i32>,
}

impl DeletedItemView {
    fn from_deleted_item(item: DeletedItem, current: &AuthedUser) -> Self {
        Self {
            item: ItemListView::from_item(item.item, current),
            deleted_at: item.deleted_at,
            deleted_by: item.deleted_by,
        }
    }
}

pub async fn list_deleted_items(
    item_service: web::Data<ItemService>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    let items = item_service
        .list_deleted_items()?
        .into_iter()
        .map(|item| DeletedItemView::from_deleted_item(item, &current))
        .collect::<Vec<_>>();
    Success::json(items)
}

#[derive(Deserialize)]
pub struct DeletedItemPreviewQuery {
    #[serde(default)]
    full: bool,
}

pub async fn preview_deleted_item(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    query: web::Query<DeletedItemPreviewQuery>,
    current: AuthedUser,
    request: HttpRequest,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    let path = item_service.get_deleted_item_preview_file(item_id.into_inner(), query.full)?;
    let file = NamedFile::open(path).map_err(|error| match error.kind() {
        std::io::ErrorKind::NotFound => KError::NotFound("预览文件不存在".into()),
        _ => error.into(),
    })?;
    let mut response = file.into_response(&request);
    response.headers_mut().insert(
        actix_web::http::header::CACHE_CONTROL,
        actix_web::http::header::HeaderValue::from_static("private, no-store"),
    );
    Ok(response)
}

pub async fn restore_item(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    item_service.restore_item(item_id.into_inner())?;
    Success::empty()
}

pub async fn purge_item(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    item_service.purge_item(item_id.into_inner())?;
    Success::empty()
}

pub async fn create_diff_group(
    item_service: web::Data<ItemService>,
    form: web::Json<CreateDiffGroupRequest>,
    current: AuthedUser,
    request: HttpRequest,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    let trace_id = request
        .headers()
        .get("X-Picfolio-Trace-Id")
        .and_then(|value| value.to_str().ok())
        .filter(|value| {
            !value.is_empty()
                && value.len() <= 64
                && value
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
        })
        .map(str::to_owned)
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());
    log::info!(
        "diff_group_create phase=request trace_id={} user_id={} cover_item_id={} requested_item_ids={:?}",
        trace_id,
        current.0.id,
        form.cover_item_id,
        form.item_ids
    );
    if let Err(error) = item_service.create_diff_group(form.cover_item_id, &form.item_ids) {
        log::warn!(
            "diff_group_create phase=failed trace_id={} cover_item_id={} error={}",
            trace_id,
            form.cover_item_id,
            error
        );
        return Err(error);
    }

    // 用一次提交后的只读查询记录真实分组，区分请求漏 ID、提交异常与前端缓存显示异常。
    match item_service.get_diff_group_items(form.cover_item_id) {
        Ok(members) => {
            let mut expected_ids = form.item_ids.clone();
            expected_ids.sort_unstable();
            expected_ids.dedup();
            let mut actual_ids = members.iter().map(|item| item.id).collect::<Vec<_>>();
            actual_ids.sort_unstable();
            if expected_ids == actual_ids {
                log::info!(
                    "diff_group_create phase=committed trace_id={} cover_item_id={} member_ids={:?}",
                    trace_id,
                    form.cover_item_id,
                    actual_ids
                );
            } else {
                log::error!(
                    "diff_group_create phase=mismatch trace_id={} cover_item_id={} expected_item_ids={:?} actual_item_ids={:?}",
                    trace_id,
                    form.cover_item_id,
                    expected_ids,
                    actual_ids
                );
            }
        }
        Err(error) => log::error!(
            "diff_group_create phase=verification_failed trace_id={} cover_item_id={} error={}",
            trace_id,
            form.cover_item_id,
            error
        ),
    }
    Success::empty()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeImagesRequest {
    pub target_item_id: i64,
    pub item_ids: Vec<i64>,
}

pub async fn merge_images(
    item_service: web::Data<ItemService>,
    form: web::Json<MergeImagesRequest>,
    guard: web::Query<SimilarityGuard>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }
    item_service.merge_images(
        form.target_item_id,
        &form.item_ids,
        current.0.id,
        guard.similarity_revision,
    )?;
    Success::empty()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeDiffGroupsRequest {
    pub cover_item_id: i64,
    pub group_cover_ids: Vec<i64>,
    #[serde(default)]
    pub item_ids: Vec<i64>,
}

pub async fn merge_diff_groups(
    item_service: web::Data<ItemService>,
    form: web::Json<MergeDiffGroupsRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }
    item_service.merge_diff_groups(form.cover_item_id, &form.group_cover_ids, &form.item_ids)?;
    Success::empty()
}

pub async fn assign_diff_cover(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    form: web::Json<AssignDiffCoverRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    item_service.assign_diff_cover(item_id.into_inner(), form.diff_cover_id)?;
    Success::empty()
}

pub async fn remove_diff_cover(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    item_service.remove_diff_cover(item_id.into_inner())?;
    Success::empty()
}

#[derive(Deserialize)]
pub struct ReorderDiffGroupRequest {
    pub expected_item_ids: Vec<i64>,
    pub item_ids: Vec<i64>,
}

pub async fn reorder_diff_group(
    service: web::Data<ItemService>,
    cover: web::Path<i64>,
    form: web::Json<ReorderDiffGroupRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }
    service.reorder_diff_group(*cover, &form.expected_item_ids, &form.item_ids)?;
    Success::empty()
}

pub async fn change_diff_group_cover(
    item_service: web::Data<ItemService>,
    cover_item_id: web::Path<i64>,
    form: web::Json<ChangeDiffGroupCoverRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    item_service.change_diff_group_cover(cover_item_id.into_inner(), form.new_cover_item_id)?;
    Success::empty()
}

pub async fn dissolve_diff_group(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }

    let item_id = item_id.into_inner();
    let items = item_service.get_diff_group_items_raw(item_id)?;
    item_service.dissolve_diff_group_by_item(item_id)?;
    let items = items
        .into_iter()
        .map(|item| ItemListView::from_item(item, &current))
        .collect::<Vec<_>>();
    Success::json(items)
}

pub async fn get_item_snapshot_file(
    item_service: web::Data<ItemService>,
    item_id: web::Path<i32>,
    current: AuthedUser,
) -> Result<NamedFile, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }

    let full_path = item_service.get_item_snapshot_file(item_id.into_inner())?;
    Ok(NamedFile::open(full_path)?)
}

pub async fn bind_item_tags_batch(
    item_tag_service: web::Data<ItemTagService>,
    form: web::Json<BatchBindItemTagRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::USER {
        return Err(KError::Forbidden);
    }

    item_tag_service.sync_tags_for_items(
        &form.item_ids,
        &form.final_tag_ids,
        current.0.id,
        current.0.role >= UserRole::MANAGER,
    )?;
    Success::empty()
}

pub async fn get_item_tags(
    item_tag_service: web::Data<ItemTagService>,
    item_id: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }

    let tag_bindings = item_tag_service.list_tags_by_item_with_creator(item_id.into_inner())?;
    let tags = tag_bindings
        .into_iter()
        .map(|binding| ItemTagView::from_binding(binding, &current))
        .collect::<Vec<_>>();
    Success::json(tags)
}

#[derive(Debug, Serialize)]
pub struct BatchItemTagsView {
    pub item_id: i64,
    pub tags: Vec<ItemTagView>,
}

pub async fn get_item_tags_batch(
    item_tag_service: web::Data<ItemTagService>,
    form: web::Json<BatchGetItemTagsRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }
    if form.item_ids.is_empty() {
        return Err(KError::BadRequest("item_ids is required".into()));
    }

    let mut result = Vec::with_capacity(form.item_ids.len());
    for item_id in &form.item_ids {
        let tags = item_tag_service
            .list_tags_by_item_with_creator(*item_id)?
            .into_iter()
            .map(|binding| ItemTagView::from_binding(binding, &current))
            .collect();
        result.push(BatchItemTagsView {
            item_id: *item_id,
            tags,
        });
    }

    Success::json(result)
}

#[derive(Debug, Serialize)]
pub struct ItemTagView {
    pub id: i64,
    pub name: String,
    pub aliases: Vec<String>,
    pub parent_id: Option<i64>,
    pub creator: i32,
    pub is_delete: bool,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub updated_at: chrono::DateTime<chrono::Utc>,
    pub allowed_actions: Vec<AllowedAction>,
}

impl ItemTagView {
    fn from_binding(
        binding: (crate::service::tag_service::Tag, i32),
        current: &AuthedUser,
    ) -> Self {
        let (tag, binding_creator) = binding;
        let can_delete = match current.0.role {
            UserRole::ADMIN | UserRole::MANAGER => true,
            UserRole::USER => binding_creator == current.0.id,
            _ => false,
        };
        let allowed_actions = if can_delete {
            vec![AllowedAction::Delete]
        } else {
            Vec::new()
        };

        Self {
            id: tag.id,
            name: tag.name,
            aliases: tag.aliases,
            parent_id: tag.parent_id,
            creator: tag.creator,
            is_delete: tag.is_delete,
            created_at: tag.created_at,
            updated_at: tag.updated_at,
            allowed_actions,
        }
    }
}

#[derive(Debug, Serialize)]
pub struct ItemListView {
    pub id: i64,
    pub name: String,

    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub created_at: chrono::DateTime<chrono::Utc>,
    #[serde(with = "crate::common::response::datetime_utc_serializer")]
    pub updated_at: chrono::DateTime<chrono::Utc>,

    pub source_url: Vec<SourceUrl>,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub duration: Option<i64>,

    pub file_type: FileType,
    pub file_path: String,
    pub file_size: Option<i64>,

    pub creator: i32,
    pub hash: Option<String>,
    pub diff_cover_id: Option<i64>,

    pub allowed_actions: Vec<AllowedAction>,
}

impl ItemListView {
    fn from_item(item: Item, current: &AuthedUser) -> Self {
        let mut allowed_actions = Vec::new();
        if matches!(current.0.role, UserRole::ADMIN | UserRole::MANAGER) {
            allowed_actions.push(AllowedAction::Edit);
            allowed_actions.push(AllowedAction::UpdateSourceUrl);
            allowed_actions.push(AllowedAction::Delete);
        }
        if current.0.role >= UserRole::USER {
            allowed_actions.push(AllowedAction::AddTag);
        }

        Self {
            id: item.id,
            name: item.name,
            created_at: item.created_at,
            updated_at: item.updated_at,
            source_url: item.source_url,
            width: item.width,
            height: item.height,
            duration: item.duration,
            file_type: item.file_type,
            file_path: item.file_path,
            file_size: item.file_size,
            creator: item.creator,
            hash: item.hash,
            diff_cover_id: item.diff_cover_id,
            allowed_actions,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::common::file_type::FileType;
    use crate::handlers::session::{Session, SessionCache};
    use crate::service::user_service::User;
    use crate::test_support::TestDatabase;
    use actix_web::{App, http::StatusCode, test as actix_test};
    use image::codecs::png::PngEncoder;
    use image::{ColorType, ImageEncoder};
    use serde_json::{Value, json};
    use std::sync::{Arc, RwLock};

    fn authed(role: UserRole) -> AuthedUser {
        authed_as(role as i32, role)
    }

    fn authed_as(id: i32, role: UserRole) -> AuthedUser {
        AuthedUser(Arc::new(Session {
            id,
            username: "test-user".into(),
            role,
        }))
    }

    fn png_bytes(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = Vec::new();
        let pixels = vec![42; (width * height * 3) as usize];
        PngEncoder::new(&mut bytes)
            .write_image(&pixels, width, height, ColorType::Rgb8.into())
            .unwrap();
        bytes
    }

    #[actix_web::test]
    async fn batch_tag_update_requires_user_role() {
        let database = TestDatabase::new();
        let service = web::Data::new(ItemTagService::new(database.pool.clone()));
        let item = database.insert_item("item", FileType::PNG);
        let tag = database.insert_tag("tag");
        let request = || {
            web::Json(BatchBindItemTagRequest {
                item_ids: vec![item],
                final_tag_ids: vec![tag],
            })
        };

        let denied =
            bind_item_tags_batch(service.clone(), request(), authed(UserRole::VISITOR)).await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        let allowed = bind_item_tags_batch(service, request(), authed(UserRole::USER)).await;
        assert!(allowed.is_ok());
        assert_eq!(database.item_tag_ids(item), vec![tag]);

        let cleared = bind_item_tags_batch(
            web::Data::new(ItemTagService::new(database.pool.clone())),
            web::Json(BatchBindItemTagRequest {
                item_ids: vec![item],
                final_tag_ids: vec![],
            }),
            authed(UserRole::USER),
        )
        .await;
        assert!(cleared.is_ok());
        assert!(database.item_tag_ids(item).is_empty());
    }

    #[actix_web::test]
    async fn merging_images_requires_manager_and_soft_deletes_only_sources() {
        let database = TestDatabase::new();
        let service = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let first = database.insert_item("first", FileType::PNG);
        let second = database.insert_item("second", FileType::PNG);
        let input = || {
            web::Json(MergeImagesRequest {
                target_item_id: first,
                item_ids: vec![first, second],
            })
        };
        assert!(matches!(
            merge_images(
                service.clone(),
                input(),
                web::Query(SimilarityGuard::default()),
                authed(UserRole::USER)
            )
            .await,
            Err(KError::Forbidden)
        ));
        assert!(service.get_item_by_id(second).is_ok());
        assert!(
            merge_images(
                service.clone(),
                input(),
                web::Query(SimilarityGuard::default()),
                authed(UserRole::MANAGER)
            )
            .await
            .is_ok()
        );
        assert!(service.get_item_by_id(first).is_ok());
        assert!(service.get_item_by_id(second).is_err());
    }

    #[actix_web::test]
    async fn merging_diff_groups_requires_manager_and_merges_entire_groups() {
        let database = TestDatabase::new();
        let service = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let ids: Vec<_> = (0..4)
            .map(|index| database.insert_item(&format!("handler-merge-{index}"), FileType::PNG))
            .collect();
        service.create_diff_group(ids[0], &ids[..2]).unwrap();
        service.create_diff_group(ids[2], &ids[2..]).unwrap();
        let input = || {
            web::Json(MergeDiffGroupsRequest {
                cover_item_id: ids[2],
                group_cover_ids: vec![ids[0], ids[2]],
                item_ids: vec![],
            })
        };
        assert!(matches!(
            merge_diff_groups(service.clone(), input(), authed(UserRole::USER)).await,
            Err(KError::Forbidden)
        ));
        assert_eq!(database.diff_cover_id(ids[1]), Some(ids[0]));
        assert!(
            merge_diff_groups(service, input(), authed(UserRole::MANAGER))
                .await
                .is_ok()
        );
        for id in &ids {
            assert_eq!(database.diff_cover_id(*id), Some(ids[2]));
        }
    }

    #[actix_web::test]
    async fn only_managers_can_reorder_a_group() {
        let database = TestDatabase::new();
        let service = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let ids: Vec<_> = (0..3)
            .map(|i| database.insert_item(&i.to_string(), FileType::PNG))
            .collect();
        service.create_diff_group(ids[0], &ids).unwrap();
        let target = vec![ids[0], ids[2], ids[1]];
        let input = || {
            web::Json(ReorderDiffGroupRequest {
                expected_item_ids: ids.clone(),
                item_ids: target.clone(),
            })
        };
        assert!(matches!(
            reorder_diff_group(
                service.clone(),
                web::Path::from(ids[0]),
                input(),
                authed(UserRole::USER)
            )
            .await,
            Err(KError::Forbidden)
        ));
        assert!(
            reorder_diff_group(
                service,
                web::Path::from(ids[0]),
                input(),
                authed(UserRole::MANAGER)
            )
            .await
            .is_ok()
        );
    }

    #[actix_web::test]
    async fn diff_group_creation_requires_manager_role() {
        let database = TestDatabase::new();
        let service = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::JPEG);
        let request = || {
            web::Json(CreateDiffGroupRequest {
                cover_item_id: cover,
                item_ids: vec![cover, member],
            })
        };

        let denied = create_diff_group(
            service.clone(),
            request(),
            authed(UserRole::USER),
            actix_web::test::TestRequest::default().to_http_request(),
        )
        .await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        let allowed = create_diff_group(
            service,
            request(),
            authed(UserRole::MANAGER),
            actix_web::test::TestRequest::default()
                .insert_header(("X-Picfolio-Trace-Id", "diff-group-test"))
                .to_http_request(),
        )
        .await;
        assert!(allowed.is_ok());
        assert_eq!(database.diff_cover_id(cover), Some(cover));
        assert_eq!(database.diff_cover_id(member), Some(cover));
    }

    #[actix_web::test]
    async fn upload_requires_manager_and_persists_valid_image_bytes() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let mut sessions = SessionCache::new();
        let user_cookie = sessions.add(User {
            id: 2,
            username: "user".into(),
            password: String::new(),
            role: UserRole::USER,
        });
        let manager_cookie = sessions.add(User {
            id: 3,
            username: "manager".into(),
            password: String::new(),
            role: UserRole::MANAGER,
        });
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(item_service.clone()))
                .app_data(web::Data::new(RwLock::new(sessions)))
                .route("/items", web::post().to(create_item)),
        )
        .await;
        let bytes = png_bytes(3, 2);

        let denied = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/items")
                .cookie(actix_web::cookie::Cookie::new("session-id", user_cookie))
                .set_payload(bytes.clone())
                .to_request(),
        )
        .await;
        assert_eq!(denied.status(), StatusCode::FORBIDDEN);
        assert!(item_service.list_item_ids().unwrap().is_empty());

        let uploaded = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/items")
                .cookie(actix_web::cookie::Cookie::new("session-id", manager_cookie))
                .set_payload(bytes.clone())
                .to_request(),
        )
        .await;
        assert_eq!(uploaded.status(), StatusCode::OK);
        let ids = item_service.list_item_ids().unwrap();
        assert_eq!(ids.len(), 1);
        assert_eq!(
            std::fs::read(item_service.get_item_original_file(ids[0]).unwrap()).unwrap(),
            bytes
        );
    }

    #[actix_web::test]
    async fn visitor_can_stream_and_download_original_media_with_attachment_header() {
        let database = TestDatabase::new();
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let bytes = png_bytes(4, 3);
        item_service.insert_from_bytes(&bytes, 1).unwrap();
        let item_id = item_service.list_item_ids().unwrap()[0];
        let mut sessions = SessionCache::new();
        let visitor_cookie = sessions.add(User {
            id: 2,
            username: "visitor".into(),
            password: String::new(),
            role: UserRole::VISITOR,
        });
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(item_service))
                .app_data(web::Data::new(RwLock::new(sessions)))
                .route("/detail/{id}", web::get().to(get_item_detail_file))
                .route("/download/{id}", web::get().to(download_item_original_file))
                .route("/snapshot/{id}", web::get().to(get_item_snapshot_file)),
        )
        .await;
        let cookie = || actix_web::cookie::Cookie::new("session-id", visitor_cookie.clone());

        for path in [format!("/detail/{item_id}"), format!("/snapshot/{item_id}")] {
            let response = actix_test::call_service(
                &app,
                actix_test::TestRequest::get()
                    .uri(&path)
                    .cookie(cookie())
                    .to_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            assert_eq!(actix_test::read_body(response).await.as_ref(), bytes);
        }

        let download = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri(&format!("/download/{item_id}"))
                .cookie(cookie())
                .to_request(),
        )
        .await;
        assert_eq!(download.status(), StatusCode::OK);
        let disposition = download
            .headers()
            .get(actix_web::http::header::CONTENT_DISPOSITION)
            .unwrap()
            .to_str()
            .unwrap()
            .to_string();
        assert!(disposition.starts_with("attachment;"));
        assert!(disposition.contains("filename="));
        assert_eq!(actix_test::read_body(download).await.as_ref(), bytes);
    }

    #[actix_web::test]
    async fn list_and_detail_responses_expose_actions_for_the_current_role() {
        let database = TestDatabase::new();
        let item_id = database.insert_item("visible", FileType::PNG);
        let item_service = ItemService::new(database.pool.clone(), database.config());
        let mut sessions = SessionCache::new();
        let visitor = sessions.add(User {
            id: 2,
            username: "visitor".into(),
            password: String::new(),
            role: UserRole::VISITOR,
        });
        let user = sessions.add(User {
            id: 3,
            username: "user".into(),
            password: String::new(),
            role: UserRole::USER,
        });
        let manager = sessions.add(User {
            id: 4,
            username: "manager".into(),
            password: String::new(),
            role: UserRole::MANAGER,
        });
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(item_service))
                .app_data(web::Data::new(RwLock::new(sessions)))
                .route("/items", web::get().to(get_items_paginated))
                .route("/items/{id}", web::get().to(get_item_by_id)),
        )
        .await;

        for (session_id, expected) in [
            (visitor.clone(), json!([])),
            (user.clone(), json!(["add_tag"])),
            (
                manager.clone(),
                json!(["edit", "update_source_url", "delete", "add_tag"]),
            ),
        ] {
            let response = actix_test::call_service(
                &app,
                actix_test::TestRequest::get()
                    .uri("/items?page=0&page_size=200&order=asc")
                    .cookie(actix_web::cookie::Cookie::new("session-id", session_id))
                    .to_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let body: Value = actix_test::read_body_json(response).await;
            assert_eq!(body[0]["id"], item_id);
            assert_eq!(body[0]["allowed_actions"], expected);
        }

        let detail = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri(&format!("/items/{item_id}"))
                .cookie(actix_web::cookie::Cookie::new("session-id", manager))
                .to_request(),
        )
        .await;
        assert_eq!(detail.status(), StatusCode::OK);
        let detail: Value = actix_test::read_body_json(detail).await;
        assert_eq!(detail["id"], item_id);
        assert_eq!(detail["diff_items"], json!([]));

        let malformed = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri("/items?tag_ids=1,invalid")
                .cookie(actix_web::cookie::Cookie::new("session-id", visitor))
                .to_request(),
        )
        .await;
        assert_eq!(malformed.status(), StatusCode::BAD_REQUEST);
    }

    #[actix_web::test]
    async fn item_mutations_require_manager_and_validate_text_fields() {
        let database = TestDatabase::new();
        let service = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        service.insert_from_bytes(&png_bytes(2, 2), 1).unwrap();
        let item_id = service.list_item_ids().unwrap()[0] as i64;

        let denied = update_item_name(
            service.clone(),
            web::Path::from(item_id),
            web::Json(UpdateItemNameRequest {
                name: "renamed".into(),
            }),
            authed(UserRole::USER),
        )
        .await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        let blank_name = update_item_name(
            service.clone(),
            web::Path::from(item_id),
            web::Json(UpdateItemNameRequest { name: "  ".into() }),
            authed(UserRole::MANAGER),
        )
        .await;
        assert!(matches!(blank_name, Err(KError::BadRequest(_))));

        update_item_name(
            service.clone(),
            web::Path::from(item_id),
            web::Json(UpdateItemNameRequest {
                name: "  renamed  ".into(),
            }),
            authed(UserRole::MANAGER),
        )
        .await
        .unwrap();
        assert_eq!(service.get_item_by_id(item_id).unwrap().name, "renamed");

        let blank_url = update_item_source_url(
            service.clone(),
            web::Path::from(item_id),
            web::Json(UpdateItemSourceUrlRequest {
                source_url: vec![SourceUrl { url: " ".into() }],
            }),
            authed(UserRole::MANAGER),
        )
        .await;
        assert!(matches!(blank_url, Err(KError::BadRequest(_))));

        update_item_source_url(
            service.clone(),
            web::Path::from(item_id),
            web::Json(UpdateItemSourceUrlRequest {
                source_url: vec![SourceUrl {
                    url: "https://example.com/source".into(),
                }],
            }),
            authed(UserRole::MANAGER),
        )
        .await
        .unwrap();
        assert_eq!(
            service.get_item_by_id(item_id).unwrap().source_url[0].url,
            "https://example.com/source"
        );

        let denied_delete = delete_item(
            service.clone(),
            web::Path::from(item_id),
            web::Query(SimilarityGuard::default()),
            authed(UserRole::USER),
        )
        .await;
        assert!(matches!(denied_delete, Err(KError::Forbidden)));
        delete_item(
            service.clone(),
            web::Path::from(item_id),
            web::Query(SimilarityGuard::default()),
            authed(UserRole::MANAGER),
        )
        .await
        .unwrap();
        assert!(matches!(
            service.get_item_by_id(item_id),
            Err(KError::BadRequest(_))
        ));
    }

    #[actix_web::test]
    async fn tag_views_only_allow_users_to_remove_their_own_bindings() {
        let database = TestDatabase::new();
        let item = database.insert_item("item", FileType::PNG);
        let tag = database.insert_tag("tag");
        let service = web::Data::new(ItemTagService::new(database.pool.clone()));
        service
            .sync_tags_for_items(&[item], &[tag], 7, true)
            .unwrap();
        let binding = service
            .list_tags_by_item_with_creator(item)
            .unwrap()
            .pop()
            .unwrap();

        let owner = ItemTagView::from_binding(binding.clone(), &authed_as(7, UserRole::USER));
        assert_eq!(owner.allowed_actions, vec![AllowedAction::Delete]);
        let other = ItemTagView::from_binding(binding.clone(), &authed_as(8, UserRole::USER));
        assert!(other.allowed_actions.is_empty());
        let manager = ItemTagView::from_binding(binding, &authed(UserRole::MANAGER));
        assert_eq!(manager.allowed_actions, vec![AllowedAction::Delete]);

        let empty = get_item_tags_batch(
            service,
            web::Json(BatchGetItemTagsRequest { item_ids: vec![] }),
            authed(UserRole::VISITOR),
        )
        .await;
        assert!(matches!(empty, Err(KError::BadRequest(_))));
    }

    #[actix_web::test]
    async fn diff_group_handlers_cover_assign_change_remove_and_dissolve() {
        let database = TestDatabase::new();
        let service = web::Data::new(ItemService::new(database.pool.clone(), database.config()));
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::JPEG);
        let added = database.insert_item("added", FileType::WEBP);

        create_diff_group(
            service.clone(),
            web::Json(CreateDiffGroupRequest {
                cover_item_id: cover,
                item_ids: vec![cover, member],
            }),
            authed(UserRole::MANAGER),
            actix_web::test::TestRequest::default().to_http_request(),
        )
        .await
        .unwrap();

        let denied = assign_diff_cover(
            service.clone(),
            web::Path::from(added),
            web::Json(AssignDiffCoverRequest {
                diff_cover_id: cover,
            }),
            authed(UserRole::USER),
        )
        .await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        assign_diff_cover(
            service.clone(),
            web::Path::from(added),
            web::Json(AssignDiffCoverRequest {
                diff_cover_id: cover,
            }),
            authed(UserRole::MANAGER),
        )
        .await
        .unwrap();
        assert_eq!(database.diff_cover_id(added), Some(cover));

        change_diff_group_cover(
            service.clone(),
            web::Path::from(cover),
            web::Json(ChangeDiffGroupCoverRequest {
                new_cover_item_id: member,
            }),
            authed(UserRole::MANAGER),
        )
        .await
        .unwrap();
        for id in [cover, member, added] {
            assert_eq!(database.diff_cover_id(id), Some(member));
        }

        remove_diff_cover(
            service.clone(),
            web::Path::from(added),
            authed(UserRole::MANAGER),
        )
        .await
        .unwrap();
        assert_eq!(database.diff_cover_id(added), None);

        dissolve_diff_group(service, web::Path::from(member), authed(UserRole::MANAGER))
            .await
            .unwrap();
        assert_eq!(database.diff_cover_id(cover), None);
        assert_eq!(database.diff_cover_id(member), None);
    }

    #[actix_web::test]
    async fn trash_preview_is_manager_only_and_only_serves_deleted_media() {
        let database = TestDatabase::new();
        let service = ItemService::new(database.pool.clone(), database.config());
        let original = png_bytes(400, 400);
        service.insert_from_bytes(&original, 1).unwrap();
        let id = service.list_item_ids().unwrap()[0] as i64;
        service.generate_item_derivatives(id as i32).unwrap();
        let mut sessions = SessionCache::new();
        let log_in = |sessions: &mut SessionCache, role: UserRole, username: &str| {
            sessions.add(User {
                id: role as i32,
                username: username.into(),
                password: String::new(),
                role,
            })
        };
        let manager = log_in(&mut sessions, UserRole::MANAGER, "manager");
        let visitor = log_in(&mut sessions, UserRole::VISITOR, "visitor");
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(service.clone()))
                .app_data(web::Data::new(RwLock::new(sessions)))
                .route("/trash/{id}/preview", web::get().to(preview_deleted_item)),
        )
        .await;
        let uri = format!("/trash/{id}/preview");
        let get = |session: &str, full: bool| {
            let path = if full {
                format!("{uri}?full=true")
            } else {
                uri.clone()
            };
            actix_test::TestRequest::get()
                .uri(&path)
                .cookie(actix_web::cookie::Cookie::new(
                    "session-id",
                    session.to_owned(),
                ))
                .to_request()
        };

        let response = actix_test::call_service(&app, get(&manager, false)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
        service.soft_delete_item(id, None).unwrap();
        let response = actix_test::call_service(&app, get(&visitor, false)).await;
        assert_eq!(response.status(), StatusCode::FORBIDDEN);

        let response = actix_test::call_service(&app, get(&manager, false)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(
            response.headers().get("cache-control").unwrap(),
            "private, no-store"
        );
        let snapshot = actix_test::read_body(response).await;
        assert_eq!(image::load_from_memory(&snapshot).unwrap().height(), 360);

        let response = actix_test::call_service(&app, get(&manager, true)).await;
        assert_eq!(response.status(), StatusCode::OK);
        assert_eq!(actix_test::read_body(response).await.as_ref(), original);
        service.restore_item(id).unwrap();
        let response = actix_test::call_service(&app, get(&manager, false)).await;
        assert_eq!(response.status(), StatusCode::NOT_FOUND);
    }

    #[actix_web::test]
    async fn batch_tag_writes_check_the_creator_of_every_removed_binding() {
        let database = TestDatabase::new();
        let cover = database.insert_item("cover", FileType::PNG);
        let member = database.insert_item("member", FileType::PNG);
        let shared = database.insert_tag("shared");
        let added = database.insert_tag("added");
        let tags = web::Data::new(ItemTagService::new(database.pool.clone()));
        tags.bind_tag(cover, shared, 7).unwrap();
        tags.bind_tag(member, shared, 8).unwrap();
        ItemService::new(database.pool.clone(), database.config())
            .create_diff_group(cover, &[cover, member])
            .unwrap();

        let input = |final_tag_ids: Vec<i64>| {
            web::Json(BatchBindItemTagRequest {
                item_ids: vec![cover],
                final_tag_ids,
            })
        };
        let result = bind_item_tags_batch(
            tags.clone(),
            input(vec![added]),
            authed_as(7, UserRole::USER),
        )
        .await;
        assert!(matches!(result, Err(KError::Forbidden)));
        assert_eq!(database.item_tag_ids(cover), vec![shared]);
        assert_eq!(database.item_tag_ids(member), vec![shared]);

        bind_item_tags_batch(
            tags.clone(),
            input(vec![shared, added]),
            authed_as(7, UserRole::USER),
        )
        .await
        .unwrap();
        assert_eq!(database.item_tag_ids(cover), vec![shared, added]);
        assert_eq!(database.item_tag_ids(member), vec![shared, added]);
        bind_item_tags_batch(
            tags.clone(),
            input(vec![shared]),
            authed_as(7, UserRole::USER),
        )
        .await
        .unwrap();
        assert_eq!(database.item_tag_ids(cover), vec![shared]);
        assert_eq!(database.item_tag_ids(member), vec![shared]);

        bind_item_tags_batch(tags, input(vec![]), authed(UserRole::MANAGER))
            .await
            .unwrap();
        assert!(database.item_tag_ids(cover).is_empty());
        assert!(database.item_tag_ids(member).is_empty());
    }

    #[actix_web::test]
    async fn batch_tag_query_preserves_item_order_and_binding_permissions() {
        let database = TestDatabase::new();
        let first = database.insert_item("first", FileType::PNG);
        let second = database.insert_item("second", FileType::JPEG);
        let tag = database.insert_tag("tag");
        crate::service::tag_service::TagService::new(database.pool.clone())
            .append_alias(tag, "tag-alias")
            .unwrap();
        let item_tag_service = ItemTagService::new(database.pool.clone());
        item_tag_service
            .sync_tags_for_items(&[first], &[tag], 7, true)
            .unwrap();
        let mut sessions = SessionCache::new();
        let owner = sessions.add(User {
            id: 7,
            username: "owner".into(),
            password: String::new(),
            role: UserRole::USER,
        });
        let other = sessions.add(User {
            id: 8,
            username: "other".into(),
            password: String::new(),
            role: UserRole::USER,
        });
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(item_tag_service))
                .app_data(web::Data::new(RwLock::new(sessions)))
                .route("/tags/batch", web::post().to(get_item_tags_batch)),
        )
        .await;

        let query = |session_id: String| {
            actix_test::TestRequest::post()
                .uri("/tags/batch")
                .cookie(actix_web::cookie::Cookie::new("session-id", session_id))
                .set_json(json!({"item_ids": [second, first]}))
                .to_request()
        };
        let response = actix_test::call_service(&app, query(owner)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = actix_test::read_body_json(response).await;
        assert_eq!(body[0]["item_id"], second);
        assert_eq!(body[0]["tags"], json!([]));
        assert_eq!(body[1]["item_id"], first);
        assert_eq!(body[1]["tags"][0]["aliases"], json!(["tag-alias"]));
        assert_eq!(body[1]["tags"][0]["allowed_actions"], json!(["delete"]));

        let response = actix_test::call_service(&app, query(other)).await;
        let body: Value = actix_test::read_body_json(response).await;
        assert_eq!(body[1]["tags"][0]["allowed_actions"], json!([]));
    }
}

#[derive(Debug, Serialize)]
pub struct ItemDetailView {
    #[serde(flatten)]
    pub item: ItemListView,
    pub diff_items: Vec<DiffGroupMember>,
}

impl ItemDetailView {
    fn from_item(item: Item, diff_items: Vec<DiffGroupMember>, current: &AuthedUser) -> Self {
        Self {
            item: ItemListView::from_item(item, current),
            diff_items,
        }
    }
}
