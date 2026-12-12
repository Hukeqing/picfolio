use crate::common::response::KError;
use crate::crawler::CrawlerError;
use crate::crawler::{
    bilibili::BilibiliConnector,
    connector::{PixivConnector, SourceConnector},
    x::XConnector,
};
use std::{collections::BTreeMap, sync::Arc};
#[derive(Clone)]
pub struct ConnectorEntry {
    pub connector: Arc<dyn SourceConnector>,
}
#[derive(Clone, Default)]
pub struct ConnectorRegistry {
    entries: BTreeMap<String, ConnectorEntry>,
}
impl ConnectorRegistry {
    pub fn production() -> Self {
        let mut registry = Self::default();
        registry.register(Arc::new(PixivConnector));
        registry.register(Arc::new(XConnector));
        registry.register(Arc::new(BilibiliConnector));
        registry
    }
    pub fn register(&mut self, connector: Arc<dyn SourceConnector>) {
        self.entries
            .insert(connector.descriptor().key, ConnectorEntry { connector });
    }
    pub fn get(&self, provider: &str) -> Result<&ConnectorEntry, KError> {
        self.entries
            .get(provider)
            .ok_or_else(|| KError::BadRequest("Unsupported source provider".into()))
    }
}
/// Return only controlled summaries, never upstream bodies, URLs or credentials.
pub fn safe_error(error: &CrawlerError) -> String {
    if let CrawlerError::UpstreamStatus(status) = error {
        let reason = match status {
            401 => "登录态未获授权",
            403 => "访问被拒绝，请检查凭据、权限和服务器出口",
            429 => "请求受限，请等待退避",
            404 => "内容不存在或不可访问",
            _ => "平台返回异常状态",
        };
        return format!("HTTP {status}，{reason}");
    }
    if let CrawlerError::Transport(code) = error {
        return match code.as_str() {
            "dns" => "平台域名解析失败",
            "connect" => "平台连接失败",
            "tls" => "平台 TLS 或证书校验失败",
            "response_read" => "平台响应读取失败",
            _ => "平台网络请求失败",
        }
        .into();
    }

    match error {
        CrawlerError::AuthenticationRequired(_) => "认证缺失或失效，请更新平台凭据",
        CrawlerError::UpstreamStatus(429) => "平台请求受限，请稍后重试",
        CrawlerError::UpstreamStatus(401 | 403) => "来源拒绝访问，请检查凭据和访问权限",
        CrawlerError::UpstreamStatus(404) => "来源内容不存在或不可访问",
        CrawlerError::UpstreamStatus(_) => "平台返回异常状态",
        CrawlerError::Timeout => "平台请求超时",
        CrawlerError::Transport(_) => "平台网络请求失败",
        CrawlerError::NoSupportedMedia => "来源没有可爬取的静态图片",
        CrawlerError::InvalidResponse(_) => "平台返回格式不兼容",
        CrawlerError::UnsafeMediaUrl(_) => "平台媒体地址未通过安全校验",
        CrawlerError::ResponseTooLarge { .. } => "平台响应超过大小限制",
    }
    .into()
}
