//! External-source crawling primitives.
//!
//! Crawlers intentionally do not depend on Items, Tags, Jobs, or database code.
//! A later intake layer owns persistence, review, scheduling, and credentials.

pub mod bilibili;
pub mod pixiv;
pub mod transport;
pub mod x;

use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpRequest {
    pub url: String,
    pub headers: Vec<(String, String)>,
    pub max_response_bytes: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub content_type: Option<String>,
    pub body: Vec<u8>,
}

/// The boundary between a platform crawler and its HTTP implementation.
///
/// Production can provide a TLS-capable client here without leaking connection
/// details into platform parsers. Tests use a deterministic in-memory transport.
pub trait HttpTransport {
    fn get(&self, request: HttpRequest) -> Result<HttpResponse, CrawlerError>;
}

#[derive(Debug, Error)]
pub enum CrawlerError {
    #[error("crawler request timed out")]
    Timeout,
    #[error("crawler request failed: {0}")]
    Transport(String),
    #[error("upstream returned HTTP {0}")]
    UpstreamStatus(u16),
    #[error("invalid upstream response: {0}")]
    InvalidResponse(String),
    #[error("source contains no supported images")]
    NoSupportedMedia,
    #[error("unsafe media URL: {0}")]
    UnsafeMediaUrl(String),
    #[error("Pixiv content requires an authenticated session: {0}")]
    AuthenticationRequired(String),
    #[error("upstream response exceeded the {limit} byte limit")]
    ResponseTooLarge { limit: usize },
}

impl CrawlerError {
    pub fn code(&self) -> &str {
        match self {
            Self::Timeout => "timeout",
            Self::Transport(code)
                if matches!(
                    code.as_str(),
                    "dns" | "connect" | "tls" | "response_read" | "network"
                ) =>
            {
                code
            }
            Self::Transport(_) => "network",
            Self::UpstreamStatus(403) => "http_403",
            Self::UpstreamStatus(429) => "http_429",
            Self::UpstreamStatus(401) => "http_401",
            Self::UpstreamStatus(_) => "http_status",
            Self::AuthenticationRequired(_) => "authentication",
            Self::NoSupportedMedia => "no_supported_media",
            Self::InvalidResponse(_) => "response_format",
            Self::UnsafeMediaUrl(_) => "unsafe_url",
            Self::ResponseTooLarge { .. } => "response_limit",
        }
    }
    /// Access restriction and rate limiting stop the current scheduled batch.
    pub fn stop_batch_status(&self) -> Option<u16> {
        match self {
            Self::UpstreamStatus(code @ (403 | 429)) => Some(*code),
            _ => None,
        }
    }
}

pub mod connector;

pub mod rate_limit;
