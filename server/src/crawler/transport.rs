use super::{CrawlerError, HttpRequest, HttpResponse, HttpTransport};
use reqwest::blocking::{Client, RequestBuilder};
use reqwest::header::{CONTENT_LENGTH, CONTENT_TYPE, COOKIE, HeaderName, HeaderValue};
use reqwest::redirect::Policy;
use std::io::Read;
use std::sync::OnceLock;
use std::time::Duration;

const PIXIV_WEB_ORIGIN: &str = "https://www.pixiv.net/";
const REQUEST_TIMEOUT_SECONDS: u64 = 60;
const CONNECT_TIMEOUT_SECONDS: u64 = 10;

/// A Pixiv login session kept only in memory.
///
/// Callers obtain it by decrypting the administrator's manually saved secret.
/// It deliberately does not implement `Debug` or serialization traits.
#[derive(Clone)]
pub struct PixivSessionCookie(String);

impl PixivSessionCookie {
    pub fn from_header(input: String) -> Result<Self, CrawlerError> {
        let fields = crate::common::credential_fields::parse_cookie_header(&input)
            .map_err(|_| CrawlerError::InvalidResponse("invalid Pixiv Cookie fields".into()))?;
        let session = fields
            .get("PHPSESSID")
            .ok_or_else(|| CrawlerError::AuthenticationRequired("Pixiv session missing".into()))?;
        Self::new(session.clone())?;
        Ok(Self(
            crate::common::credential_fields::cookie_header(&fields)
                .map_err(|_| CrawlerError::InvalidResponse("invalid Pixiv Cookie fields".into()))?,
        ))
    }
    pub fn new(input: String) -> Result<Self, CrawlerError> {
        let input = input.trim();
        let value = input.strip_prefix("PHPSESSID=").unwrap_or(input);
        if value.is_empty()
            || value.len() > 512
            || !value
                .bytes()
                .all(|byte| byte.is_ascii_graphic() && !matches!(byte, b';' | b',' | b'\\' | b'"'))
        {
            return Err(CrawlerError::InvalidResponse(
                "invalid Pixiv session cookie".into(),
            ));
        }
        Ok(Self(format!("PHPSESSID={value}")))
    }

    pub fn as_header_value(&self) -> &str {
        &self.0
    }
}

/// Blocking HTTP transport for the synchronous Job Worker.
///
/// Redirects are disabled so a manually supplied session cookie is never sent
/// to a redirect target. The cookie is attached only to `www.pixiv.net`; media
/// downloads from `i.pximg.net` use their Pixiv Referer but no session cookie.
#[derive(Clone)]
pub struct PixivHttpTransport {
    client: Client,
    session_cookie: Option<PixivSessionCookie>,
}

impl PixivHttpTransport {
    pub fn public() -> Result<Self, CrawlerError> {
        Self::new(None)
    }

    pub fn authenticated(session_cookie: PixivSessionCookie) -> Result<Self, CrawlerError> {
        Self::new(Some(session_cookie))
    }

    fn new(session_cookie: Option<PixivSessionCookie>) -> Result<Self, CrawlerError> {
        let client = crawler_client()?.clone();
        Ok(Self {
            client,
            session_cookie,
        })
    }
}

// Cookies are attached per request and never stored in the shared client.
pub(super) fn crawler_client() -> Result<&'static Client, CrawlerError> {
    static CLIENT: OnceLock<Result<Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            Client::builder()
                .connect_timeout(Duration::from_secs(CONNECT_TIMEOUT_SECONDS))
                .timeout(Duration::from_secs(REQUEST_TIMEOUT_SECONDS))
                .redirect(Policy::none())
                .build()
                .map_err(|_| "network".to_string())
        })
        .as_ref()
        .map_err(|error| CrawlerError::Transport(error.clone()))
}

impl HttpTransport for PixivHttpTransport {
    fn get(&self, request: HttpRequest) -> Result<HttpResponse, CrawlerError> {
        let url = reqwest::Url::parse(&request.url)
            .map_err(|error| CrawlerError::UnsafeMediaUrl(error.to_string()))?;
        let is_pixiv_web = url.as_str().starts_with(PIXIV_WEB_ORIGIN);
        let is_pixiv_media = url.as_str().starts_with("https://i.pximg.net/");
        if !is_pixiv_web && !is_pixiv_media {
            return Err(CrawlerError::UnsafeMediaUrl(request.url));
        }

        let mut builder = self.client.get(url);
        for (name, value) in request.headers {
            let name = HeaderName::from_bytes(name.as_bytes()).map_err(|error| {
                CrawlerError::Transport(format!("invalid crawler request header name: {error}"))
            })?;
            let value = HeaderValue::from_str(&value).map_err(|error| {
                CrawlerError::Transport(format!("invalid crawler request header value: {error}"))
            })?;
            builder = builder.header(name, value);
        }
        if is_pixiv_web && let Some(cookie) = &self.session_cookie {
            builder = builder.header(COOKIE, cookie.as_header_value());
        }

        let _permit = super::rate_limit::pixiv().acquire();
        send_bounded(builder, request.max_response_bytes)
    }
}

pub(super) fn send_bounded(
    builder: RequestBuilder,
    max_response_bytes: usize,
) -> Result<HttpResponse, CrawlerError> {
    let response = builder.send().map_err(|error| {
        if error.is_timeout() {
            CrawlerError::Timeout
        } else {
            CrawlerError::Transport(classify_transport(&error).into())
        }
    })?;
    if let Some(length) = response
        .headers()
        .get(CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        && length > max_response_bytes
    {
        return Err(CrawlerError::ResponseTooLarge {
            limit: max_response_bytes,
        });
    }
    let status = response.status().as_u16();
    let content_type = response
        .headers()
        .get(CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .map(str::to_string);
    let mut body = Vec::with_capacity(max_response_bytes.min(64 * 1024));
    response
        .take(max_response_bytes as u64 + 1)
        .read_to_end(&mut body)
        .map_err(|_error| CrawlerError::Transport("response_read".into()))?;
    if body.len() > max_response_bytes {
        return Err(CrawlerError::ResponseTooLarge {
            limit: max_response_bytes,
        });
    }
    Ok(HttpResponse {
        status,
        content_type,
        body,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn session_cookie_rejects_empty_and_control_characters() {
        let multi =
            PixivSessionCookie::from_header("PHPSESSID=test; device_token=abc==".into()).unwrap();
        assert_eq!(
            multi.as_header_value(),
            "PHPSESSID=test; device_token=abc=="
        );
        assert!(PixivSessionCookie::from_header("device_token=test".into()).is_err());
        assert!(
            PixivSessionCookie::from_header("PHPSESSID=test; device_token=one\r\nHost:bad".into())
                .is_err()
        );
        assert!(PixivSessionCookie::new("  ".into()).is_err());
        assert!(PixivSessionCookie::new("a\nb".into()).is_err());
        assert!(PixivSessionCookie::new("abc; other=secret".into()).is_err());
        assert_eq!(
            PixivSessionCookie::new("value".into())
                .unwrap()
                .as_header_value(),
            "PHPSESSID=value"
        );
        assert!(PixivSessionCookie::new("PHPSESSID=value".into()).is_ok());
    }
}

fn classify_transport(error: &reqwest::Error) -> &'static str {
    // Inspect locally for classification only; never persist or log the raw chain.
    let mut source = std::error::Error::source(error);
    while let Some(e) = source {
        let text = e.to_string().to_ascii_lowercase();
        if text.contains("dns")
            || text.contains("resolve")
            || text.contains("name or service not known")
        {
            return "dns";
        }
        if text.contains("tls") || text.contains("certificate") {
            return "tls";
        }
        source = e.source();
    }
    if error.is_connect() {
        "connect"
    } else {
        "network"
    }
}
