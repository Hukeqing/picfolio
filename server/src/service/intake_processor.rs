//! Reusable parse/stage operation. Scheduling belongs solely to CrawlerService.
use crate::common::{
    env::AppConfig,
    file_type::{FileKind, FileType},
    response::KError,
};
use crate::crawler::CrawlerError;
use crate::service::{
    connector_registry::ConnectorRegistry,
    intake_service::{IntakeGuard, IntakeRecord, IntakeService},
    item_service::ItemService,
};
use chrono::Utc;
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};
#[derive(Default)]
pub struct ProcessResult {
    pub status: Option<u16>,
    pub network: bool,
    pub authentication: bool,
    pub stale: bool,
}
#[derive(Clone)]
pub struct IntakeProcessor {
    pub connectors: ConnectorRegistry,
    pub intakes: IntakeService,
    pub item_service: ItemService,
    pub config: Arc<AppConfig>,
}
impl IntakeProcessor {
    pub fn process(
        &self,
        intake: &IntakeRecord,
        credential: Option<&str>,
        guard: &IntakeGuard,
    ) -> ProcessResult {
        let mut stop_status = None;
        let mut failed_index = None;
        let mut crawler_failure = None;
        let mut network = false;
        let mut authentication = false;
        let mut terminal = false;
        let result = (|| -> Result<(), KError> {
            let entry = self.connectors.get(&intake.provider)?;
            match intake.status.as_str() {
                "resolving" => {
                    let artwork = entry
                        .connector
                        .content(&intake.source_key, credential)
                        .map_err(|error| {
                            stop_status = error.stop_batch_status();
                            network =
                                matches!(error, CrawlerError::Transport(_) | CrawlerError::Timeout);
                            authentication = matches!(
                                error,
                                CrawlerError::AuthenticationRequired(_)
                                    | CrawlerError::UpstreamStatus(401)
                            );
                            terminal = matches!(error, CrawlerError::NoSupportedMedia);
                            crawler_failure = Some(crawler_error_message(
                                "作品解析",
                                &error,
                                credential.is_some(),
                            ));
                            KError::BadGateway("Source content detail failed".into())
                        })?;
                    if artwork.published_at.is_none()
                        && !(intake.provider == "bilibili"
                            && crate::crawler::bilibili::is_image_key(&intake.source_key))
                    {
                        return Err(KError::BadGateway("Artwork publish time is missing".into()));
                    }
                    let mut metadata =
                        serde_json::json!({"title": artwork.title, "tags": artwork.tags});
                    if !artwork.author_key.is_empty() {
                        metadata["author_key"] = artwork.author_key.into();
                    }
                    if let Some(name) = artwork.author_name.filter(|name| !name.trim().is_empty()) {
                        metadata["author_name"] = name.into();
                    }
                    self.intakes.resolved_guarded(
                        intake.id,
                        artwork.published_at,
                        metadata,
                        artwork.media,
                        Some(guard),
                    )
                }
                "downloading" => {
                    let now = Utc::now().timestamp();
                    let next = intake.media.iter().find(|media| {
                        matches!(media.status.as_str(), "queued" | "retrying" | "downloading")
                            && media.next_retry_at.is_none_or(|at| at <= now)
                    });
                    let Some(media) = next else {
                        let due = intake
                            .media
                            .iter()
                            .filter_map(|media| media.next_retry_at)
                            .min()
                            .unwrap_or(now + 30);
                        return self.intakes.defer_until(intake.id, due);
                    };
                    failed_index = Some(media.media_index);
                    let relative_path = format!(
                        "intake-staging/{}/{}/original",
                        intake.id, media.media_index
                    );
                    let path = self.config.cache_dir().join(&relative_path);
                    let bytes = if path.exists() {
                        fs::read(&path)?
                    } else {
                        entry
                            .connector
                            .download(&media.original_url, credential)
                            .map_err(|error| {
                                stop_status = error.stop_batch_status();
                                network = matches!(
                                    error,
                                    CrawlerError::Transport(_) | CrawlerError::Timeout
                                );
                                authentication = matches!(
                                    error,
                                    CrawlerError::AuthenticationRequired(_)
                                        | CrawlerError::UpstreamStatus(401)
                                );
                                crawler_failure = Some(crawler_error_message(
                                    "图片下载",
                                    &error,
                                    credential.is_some(),
                                ));
                                KError::BadGateway("Source media download failed".into())
                            })?
                            .body
                    };
                    let file_type = FileType::from_bytes(&bytes);
                    if file_type.kind() != FileKind::IMAGE {
                        return Err(KError::BadRequest(
                            "Downloaded media is not an image".into(),
                        ));
                    }
                    if !path.exists() {
                        write_staging_file(&path, &bytes)?;
                    }
                    let hash = format!("{:x}", Sha256::digest(&bytes));
                    let mime = match file_type {
                        FileType::JPEG => "image/jpeg",
                        FileType::PNG => "image/png",
                        FileType::WEBP => "image/webp",
                        FileType::GIF => "image/gif",
                        FileType::AVIF => "image/avif",
                        FileType::HEIC => "image/heic",
                        FileType::PSD => "image/vnd.adobe.photoshop",
                        _ => "application/octet-stream",
                    };
                    self.intakes.media_staged_guarded(
                        intake.id,
                        media.media_index,
                        &relative_path,
                        &hash,
                        bytes.len() as i64,
                        mime,
                        Some(guard),
                    )
                }
                "importing" => {
                    let paths: Vec<_> = intake
                        .media
                        .iter()
                        .filter(|media| media.selected == Some(true))
                        .map(|media| {
                            (
                                media.media_index,
                                self.config.cache_dir().join(format!(
                                    "intake-staging/{}/{}/original",
                                    intake.id, media.media_index
                                )),
                            )
                        })
                        .collect();
                    self.item_service.import_approved_intake(intake.id, &paths)
                }
                _ => Err(KError::Conflict("Intake is not claimable".into())),
            }
        })();
        if let Err(error) = result {
            if matches!(error, KError::Conflict(_)) {
                let _ = self.intakes.release_claim(intake.id, intake.state_version);
                return ProcessResult {
                    stale: true,
                    ..Default::default()
                };
            }
            let message = crawler_failure.unwrap_or_else(|| safe_error(&error));
            self.intakes
                .mark_failed_guarded(intake.id, failed_index, &message, terminal, Some(guard))
                .ok();
        }
        ProcessResult {
            status: stop_status,
            network,
            authentication,
            stale: false,
        }
    }
}
fn write_staging_file(path: &Path, bytes: &[u8]) -> Result<(), KError> {
    let parent = path
        .parent()
        .ok_or_else(|| KError::BadRequest("Invalid staging path".into()))?;
    fs::create_dir_all(parent)?;
    let temporary = PathBuf::from(format!("{}.part", path.display()));
    fs::write(&temporary, bytes)?;
    fs::rename(temporary, path)?;
    Ok(())
}

// Only enum discriminants, numeric limits and status codes may enter persisted errors.
fn crawler_error_message(stage: &str, error: &CrawlerError, authenticated: bool) -> String {
    let reason = match error {
        CrawlerError::UpstreamStatus(401) if authenticated => {
            "HTTP 401，登录态未获授权，请检查平台凭据".into()
        }
        CrawlerError::UpstreamStatus(status @ (401 | 403)) if !authenticated => {
            format!("HTTP {status}，公开来源拒绝访问")
        }
        CrawlerError::UpstreamStatus(403) => {
            "HTTP 403，访问被拒绝，请检查访问权限、登录态和服务器出口限制".into()
        }
        CrawlerError::UpstreamStatus(404) => {
            "HTTP 404，作品或图片不可访问，可能已删除或转为非公开".into()
        }
        CrawlerError::UpstreamStatus(429) => "HTTP 429，请求受限，请稍后重试".into(),
        CrawlerError::UpstreamStatus(status) => format!("HTTP {status}，上游响应异常"),
        CrawlerError::Timeout => "请求超时，请检查服务器到来源平台及媒体域名的连接".into(),
        CrawlerError::Transport(_) => {
            "网络请求失败，请检查服务器的 DNS、代理、TLS 和出口连通性".into()
        }
        CrawlerError::AuthenticationRequired(_) => {
            "内容需要登录权限，请更新平台凭据 并检查账号访问权限".into()
        }
        CrawlerError::NoSupportedMedia => "来源没有可爬取的静态图片".into(),
        CrawlerError::InvalidResponse(_) => {
            "返回内容不符合预期，可能是登录页、访问限制或接口响应变化".into()
        }
        CrawlerError::UnsafeMediaUrl(_) => "图片地址未通过域名安全校验".into(),
        CrawlerError::ResponseTooLarge { limit } => format!("响应超过大小限制（{limit} 字节）"),
    };
    format!("来源 {stage}失败（{}）：{reason}", error.code())
}

fn safe_error(error: &KError) -> String {
    match error {
        KError::Conflict(message) => message.clone(),
        KError::BadRequest(message) => message.clone(),
        KError::BadGateway(message) if message == "Pixiv session is not configured" => {
            "尚未配置 Pixiv Cookie，请在设置中保存当前管理员的登录态".into()
        }
        KError::BadGateway(message) if message == "Pixiv transport unavailable" => {
            "Pixiv HTTP 客户端初始化失败，请检查服务器运行环境".into()
        }
        KError::BadGateway(_) => "来源请求或媒体下载失败".into(),
        _ => "Intake processing failed".into(),
    }
}
