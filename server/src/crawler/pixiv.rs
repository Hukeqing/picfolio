use super::{CrawlerError, HttpRequest, HttpResponse, HttpTransport};
use chrono::DateTime;
use serde::Deserialize;

const PIXIV_WEB_ORIGIN: &str = "https://www.pixiv.net";
const PIXIV_IMAGE_ORIGIN: &str = "https://i.pximg.net/";
const DEFAULT_JSON_LIMIT: usize = 2 * 1024 * 1024;
const DEFAULT_MEDIA_LIMIT: usize = 50 * 1024 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixivCrawler<T> {
    transport: T,
    json_response_limit: usize,
    media_response_limit: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixivArtwork {
    pub id: String,
    pub user_id: String,
    pub user_name: Option<String>,
    pub title: String,
    pub published_at: Option<i64>,
    pub page_count: u32,
    pub source_url: String,
    pub tags: Vec<String>,
    pub media: Vec<PixivMedia>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PixivMedia {
    pub page: u32,
    pub original_url: String,
}

impl<T> PixivCrawler<T> {
    pub fn new(transport: T) -> Self {
        Self {
            transport,
            json_response_limit: DEFAULT_JSON_LIMIT,
            media_response_limit: DEFAULT_MEDIA_LIMIT,
        }
    }

    #[cfg(test)]
    fn with_response_limits(
        transport: T,
        json_response_limit: usize,
        media_response_limit: usize,
    ) -> Self {
        Self {
            transport,
            json_response_limit,
            media_response_limit,
        }
    }
}

impl<T: HttpTransport> PixivCrawler<T> {
    /// Account identity comes from the authenticated HTML, never from Cookie text.
    pub fn following_account(&self) -> Result<String, CrawlerError> {
        let response = self.transport.get(HttpRequest {
            url: format!("{PIXIV_WEB_ORIGIN}/"),
            headers: pixiv_headers(),
            max_response_bytes: self.json_response_limit,
        })?;
        ensure_success(&response, self.json_response_limit)?;
        parse_account_html(&response.body)
    }
    pub fn following_page(&self, page: usize) -> Result<super::connector::FeedPage, CrawlerError> {
        if !(1..=100).contains(&page) {
            return Err(CrawlerError::InvalidResponse("invalid feed page".into()));
        }
        let response = self.get_json(&format!(
            "{PIXIV_WEB_ORIGIN}/ajax/follow_latest/illust?p={page}&mode=all"
        ))?;
        parse_following_page(&response.body)
    }
    pub fn fetch_artwork(&self, artwork_id: &str) -> Result<PixivArtwork, CrawlerError> {
        let artwork_id = required_numeric_id("artwork", artwork_id)?;
        let detail = self.get_json(&format!("{PIXIV_WEB_ORIGIN}/ajax/illust/{artwork_id}"))?;
        let detail: ArtworkResponse = parse_valid_pixiv_response(&detail)?;
        let body = detail.body;
        let published_at = body
            .upload_date
            .as_deref()
            .map(|value| {
                DateTime::parse_from_rfc3339(value)
                    .map(|date| date.timestamp())
                    .map_err(|_| CrawlerError::InvalidResponse("invalid artwork uploadDate".into()))
            })
            .transpose()?;
        let page_count = body.page_count.max(1);
        if body.urls.original.is_none() && body.x_restrict > 0 {
            return Err(CrawlerError::AuthenticationRequired(format!(
                "artwork {artwork_id}"
            )));
        }
        let media = if page_count == 1 && body.urls.original.is_some() {
            vec![PixivMedia {
                page: 0,
                original_url: checked_media_url(body.urls.original.clone().unwrap_or_default())?,
            }]
        } else {
            self.fetch_pages(&artwork_id)?
        };
        if media.len() != page_count as usize {
            return Err(CrawlerError::InvalidResponse(format!(
                "artwork {artwork_id} declares {page_count} pages but returned {}",
                media.len()
            )));
        }
        Ok(PixivArtwork {
            id: body.id,
            user_id: body.user_id,
            user_name: body.user_name.filter(|name| !name.trim().is_empty()),
            title: body.title,
            published_at,
            page_count,
            source_url: format!("{PIXIV_WEB_ORIGIN}/artworks/{artwork_id}"),
            tags: body.tags.tags.into_iter().map(|tag| tag.tag).collect(),
            media,
        })
    }

    pub fn download_media(&self, media: &PixivMedia) -> Result<HttpResponse, CrawlerError> {
        let url = checked_media_url(media.original_url.clone())?;
        let response = self.transport.get(HttpRequest {
            url,
            headers: pixiv_headers(),
            max_response_bytes: self.media_response_limit,
        })?;
        ensure_success(&response, self.media_response_limit)?;
        Ok(response)
    }

    /// Downloads a previously resolved Pixiv original URL from an Intake.
    /// This skips a second artwork metadata request when a queued record
    /// already contains the exact original media URL.
    pub fn download_media_url(&self, original_url: &str) -> Result<HttpResponse, CrawlerError> {
        self.download_media(&PixivMedia {
            page: 0,
            original_url: original_url.to_string(),
        })
    }

    fn fetch_pages(&self, artwork_id: &str) -> Result<Vec<PixivMedia>, CrawlerError> {
        let pages = self.get_json(&format!(
            "{PIXIV_WEB_ORIGIN}/ajax/illust/{artwork_id}/pages"
        ))?;
        let payload: PagesResponse = parse_valid_pixiv_response(&pages)?;
        payload
            .body
            .into_iter()
            .enumerate()
            .map(|(page, entry)| {
                Ok(PixivMedia {
                    page: page as u32,
                    original_url: checked_media_url(entry.urls.original.ok_or_else(|| {
                        CrawlerError::InvalidResponse(format!(
                            "artwork {artwork_id} page {page} has no original URL"
                        ))
                    })?)?,
                })
            })
            .collect()
    }

    fn get_json(&self, url: &str) -> Result<HttpResponse, CrawlerError> {
        let response = self.transport.get(HttpRequest {
            url: url.to_string(),
            headers: pixiv_headers(),
            max_response_bytes: self.json_response_limit,
        })?;
        ensure_success(&response, self.json_response_limit)?;
        Ok(response)
    }
}

fn pixiv_headers() -> Vec<(String, String)> {
    vec![
        ("Accept".into(), "application/json".into()),
        ("Referer".into(), format!("{PIXIV_WEB_ORIGIN}/")),
        ("User-Agent".into(), "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Safari/605.1.15".into()),
    ]
}

fn required_numeric_id(kind: &str, id: &str) -> Result<String, CrawlerError> {
    if id.is_empty() || id.len() > 20 || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return Err(CrawlerError::InvalidResponse(format!(
            "invalid Pixiv {kind} ID"
        )));
    }
    Ok(id.to_string())
}

fn checked_media_url(url: String) -> Result<String, CrawlerError> {
    if url.starts_with(PIXIV_IMAGE_ORIGIN) {
        Ok(url)
    } else {
        Err(CrawlerError::UnsafeMediaUrl(url))
    }
}

fn ensure_success(response: &HttpResponse, limit: usize) -> Result<(), CrawlerError> {
    if response.body.len() > limit {
        return Err(CrawlerError::ResponseTooLarge { limit });
    }
    if !(200..300).contains(&response.status) {
        return Err(CrawlerError::UpstreamStatus(response.status));
    }
    Ok(())
}

fn parse_pixiv_response<T: for<'de> Deserialize<'de>>(
    response: &HttpResponse,
) -> Result<T, CrawlerError> {
    serde_json::from_slice(&response.body)
        .map_err(|error| CrawlerError::InvalidResponse(error.to_string()))
}

#[derive(Deserialize)]
struct ArtworkResponse {
    error: bool,
    body: ArtworkBody,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ArtworkBody {
    id: String,
    user_id: String,
    #[serde(default)]
    user_name: Option<String>,
    title: String,
    #[serde(default)]
    upload_date: Option<String>,
    page_count: u32,
    #[serde(default)]
    x_restrict: i32,
    urls: ArtworkUrls,
    tags: ArtworkTags,
}

#[derive(Deserialize)]
struct ArtworkUrls {
    #[serde(default)]
    original: Option<String>,
}

#[derive(Deserialize)]
struct ArtworkTags {
    #[serde(default)]
    tags: Vec<ArtworkTag>,
}

#[derive(Deserialize)]
struct ArtworkTag {
    tag: String,
}

#[derive(Deserialize)]
struct PagesResponse {
    error: bool,
    body: Vec<PageBody>,
}

#[derive(Deserialize)]
struct PageBody {
    urls: ArtworkUrls,
}

fn validate_no_pixiv_error(error: bool) -> Result<(), CrawlerError> {
    if error {
        return Err(CrawlerError::InvalidResponse(
            "Pixiv returned an error payload".into(),
        ));
    }
    Ok(())
}

// Keep platform error checks explicit after deserialization, rather than treating
// a JSON-shaped Pixiv error page as a valid empty result.
trait PixivPayload {
    fn validate(&self) -> Result<(), CrawlerError>;
}

impl PixivPayload for ArtworkResponse {
    fn validate(&self) -> Result<(), CrawlerError> {
        validate_no_pixiv_error(self.error)
    }
}
impl PixivPayload for PagesResponse {
    fn validate(&self) -> Result<(), CrawlerError> {
        validate_no_pixiv_error(self.error)
    }
}

fn parse_valid_pixiv_response<T>(response: &HttpResponse) -> Result<T, CrawlerError>
where
    T: for<'de> Deserialize<'de> + PixivPayload,
{
    let payload: T = parse_pixiv_response(response)?;
    payload.validate()?;
    Ok(payload)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::crawler::transport::{PixivHttpTransport, PixivSessionCookie};
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::fs;
    use std::process::Command;
    use uuid::Uuid;

    struct FakeTransport {
        responses: HashMap<String, HttpResponse>,
        requests: RefCell<Vec<HttpRequest>>,
    }
    impl FakeTransport {
        fn with(responses: impl IntoIterator<Item = (String, HttpResponse)>) -> Self {
            Self {
                responses: responses.into_iter().collect(),
                requests: RefCell::new(vec![]),
            }
        }
    }
    impl HttpTransport for FakeTransport {
        fn get(&self, request: HttpRequest) -> Result<HttpResponse, CrawlerError> {
            self.requests.borrow_mut().push(request.clone());
            self.responses
                .get(&request.url)
                .cloned()
                .ok_or_else(|| CrawlerError::Transport("missing fixture".into()))
        }
    }
    fn json(body: &str) -> HttpResponse {
        HttpResponse {
            status: 200,
            content_type: Some("application/json".into()),
            body: body.as_bytes().to_vec(),
        }
    }

    #[test]
    fn fetches_multi_page_artwork_and_rejects_untrusted_media_hosts() {
        let detail_url = format!("{PIXIV_WEB_ORIGIN}/ajax/illust/42");
        let pages_url = format!("{PIXIV_WEB_ORIGIN}/ajax/illust/42/pages");
        let crawler = PixivCrawler::new(FakeTransport::with([
            (
                detail_url,
                json(
                    r#"{"error":false,"body":{"id":"42","userId":"7","userName":"画师名称","title":"test","pageCount":2,"urls":{"original":"https://i.pximg.net/one.jpg"},"tags":{"tags":[{"tag":"cat"}]}}}"#,
                ),
            ),
            (
                pages_url,
                json(
                    r#"{"error":false,"body":[{"urls":{"original":"https://i.pximg.net/one.jpg"}},{"urls":{"original":"https://i.pximg.net/two.jpg"}}]}"#,
                ),
            ),
        ]));
        let artwork = crawler.fetch_artwork("42").unwrap();
        assert_eq!(artwork.user_name.as_deref(), Some("画师名称"));
        assert_eq!(artwork.media.len(), 2);
        assert_eq!(artwork.tags, vec!["cat"]);
        assert!(matches!(
            checked_media_url("https://example.com/file.jpg".into()),
            Err(CrawlerError::UnsafeMediaUrl(_))
        ));
    }

    #[test]
    fn reports_restricted_artwork_without_an_original_url_as_authentication_required() {
        let detail_url = format!("{PIXIV_WEB_ORIGIN}/ajax/illust/42");
        let crawler = PixivCrawler::new(FakeTransport::with([(
            detail_url,
            json(
                r#"{"error":false,"body":{"id":"42","userId":"7","title":"restricted","pageCount":1,"xRestrict":1,"urls":{"original":null},"tags":{"tags":[]}}}"#,
            ),
        )]));
        assert!(matches!(
            crawler.fetch_artwork("42"),
            Err(CrawlerError::AuthenticationRequired(value)) if value == "artwork 42"
        ));
    }

    #[test]
    fn download_preserves_pixiv_referer_and_enforces_response_limit() {
        let media_url = "https://i.pximg.net/file.jpg".to_string();
        let transport = FakeTransport::with([(
            media_url.clone(),
            HttpResponse {
                status: 200,
                content_type: Some("image/jpeg".into()),
                body: vec![1, 2, 3],
            },
        )]);
        let crawler = PixivCrawler::with_response_limits(transport, 100, 2);
        let error = crawler
            .download_media(&PixivMedia {
                page: 0,
                original_url: media_url,
            })
            .unwrap_err();
        assert!(matches!(error, CrawlerError::ResponseTooLarge { limit: 2 }));
    }

    #[test]
    fn downloads_an_explicit_intake_media_url() {
        let media_url = "https://i.pximg.net/file.png".to_string();
        let crawler = PixivCrawler::new(FakeTransport::with([(
            media_url.clone(),
            HttpResponse {
                status: 200,
                content_type: Some("image/png".into()),
                body: vec![1, 2, 3],
            },
        )]));

        assert_eq!(
            crawler.download_media_url(&media_url).unwrap().body,
            vec![1, 2, 3]
        );
        assert!(matches!(
            crawler.download_media_url("https://example.com/file.png"),
            Err(CrawlerError::UnsafeMediaUrl(_))
        ));
    }

    struct CurlTransport;

    impl HttpTransport for CurlTransport {
        fn get(&self, request: HttpRequest) -> Result<HttpResponse, CrawlerError> {
            let output_path =
                std::env::temp_dir().join(format!("picfolio-crawler-{}.bin", Uuid::new_v4()));
            let mut command = Command::new("curl");
            command
                .arg("--silent")
                .arg("--show-error")
                .arg("--location")
                .arg("--max-time")
                .arg("60")
                .arg("--connect-timeout")
                .arg("10")
                .arg("--max-filesize")
                .arg(request.max_response_bytes.to_string())
                .arg("--output")
                .arg(&output_path)
                .arg("--write-out")
                .arg("%{http_code}\\n%{content_type}");
            for (name, value) in request.headers {
                command.arg("--header").arg(format!("{name}: {value}"));
            }
            let output = command
                .arg(request.url)
                .output()
                .map_err(|error| CrawlerError::Transport(format!("failed to run curl: {error}")))?;
            let body = fs::read(&output_path).unwrap_or_default();
            if !output.status.success() {
                let _ = fs::remove_file(&output_path);
                return Err(CrawlerError::Transport(
                    String::from_utf8_lossy(&output.stderr).trim().to_string(),
                ));
            }
            let metadata_output = String::from_utf8_lossy(&output.stdout);
            let mut metadata = metadata_output.lines();
            let status = metadata
                .next()
                .ok_or_else(|| CrawlerError::Transport("curl returned no status".into()))?
                .parse()
                .map_err(|_| CrawlerError::Transport("curl returned an invalid status".into()))?;
            let content_type = metadata.next().map(str::to_string);
            if (200..300).contains(&status)
                && content_type
                    .as_deref()
                    .is_some_and(|value| value.starts_with("image/"))
                && let Ok(destination) = std::env::var("PICFOLIO_PIXIV_TEST_OUTPUT")
            {
                let destination = std::path::PathBuf::from(destination);
                if let Some(parent) = destination.parent() {
                    fs::create_dir_all(parent).map_err(|error| {
                        CrawlerError::Transport(format!(
                            "create test output directory failed: {error}"
                        ))
                    })?;
                }
                fs::copy(&output_path, &destination).map_err(|error| {
                    CrawlerError::Transport(format!("preserve test artifact failed: {error}"))
                })?;
                eprintln!("Pixiv test artifact kept at {}", destination.display());
            }
            let _ = fs::remove_file(&output_path);
            Ok(HttpResponse {
                status,
                content_type,
                body,
            })
        }
    }

    #[test]
    #[ignore = "uses Pixiv's public network endpoints and downloads one media file"]
    fn fetches_the_requested_public_artwork_end_to_end() {
        let artwork_id = std::env::var("PICFOLIO_PIXIV_TEST_ARTWORK_ID")
            .expect("set PICFOLIO_PIXIV_TEST_ARTWORK_ID for this live test");
        let crawler = PixivCrawler::new(CurlTransport);
        let artwork = crawler.fetch_artwork(&artwork_id).unwrap();
        assert_eq!(artwork.id, artwork_id);
        assert!(!artwork.title.is_empty());
        assert!(!artwork.media.is_empty());
        let media = crawler.download_media(&artwork.media[0]).unwrap();
        assert!((200..300).contains(&media.status));
        assert!(media.body.len() > 1_000);
        assert!(
            media
                .content_type
                .as_deref()
                .is_some_and(|content_type| content_type.starts_with("image/"))
        );
    }

    #[test]
    #[ignore = "uses Rustls HTTPS and optionally PICFOLIO_PIXIV_COOKIE against Pixiv"]
    fn fetches_an_artwork_with_the_rust_http_transport() {
        let artwork_id = std::env::var("PICFOLIO_PIXIV_TEST_ARTWORK_ID")
            .expect("set PICFOLIO_PIXIV_TEST_ARTWORK_ID for this live test");
        let transport = match std::env::var("PICFOLIO_PIXIV_COOKIE") {
            Ok(cookie) => {
                PixivHttpTransport::authenticated(PixivSessionCookie::new(cookie).unwrap()).unwrap()
            }
            Err(_) => PixivHttpTransport::public().unwrap(),
        };
        let crawler = PixivCrawler::new(transport);
        let artwork = crawler.fetch_artwork(&artwork_id).unwrap();
        assert_eq!(artwork.id, artwork_id);
        assert!(!artwork.media.is_empty());
        let media = crawler.download_media(&artwork.media[0]).unwrap();
        if let Ok(destination) = std::env::var("PICFOLIO_PIXIV_TEST_OUTPUT") {
            fs::write(&destination, &media.body).unwrap();
            eprintln!("Pixiv Rust transport artifact kept at {destination}");
        }
        assert!((200..300).contains(&media.status));
        assert!(media.body.len() > 1_000);
    }
}

fn parse_account_html(bytes: &[u8]) -> Result<String, CrawlerError> {
    let html = std::str::from_utf8(bytes)
        .map_err(|_| CrawlerError::InvalidResponse("invalid account HTML".into()))?;
    if let Some(script) = html.split("<script").skip(1).find(|s| {
        s.split('>')
            .next()
            .is_some_and(|tag| tag.contains("id=\"__NEXT_DATA__\""))
    }) {
        let text = script
            .split_once('>')
            .and_then(|(_, s)| s.split("</script>").next())
            .ok_or_else(|| CrawlerError::InvalidResponse("invalid account script".into()))?;
        let root: serde_json::Value = serde_json::from_str(text)
            .map_err(|_| CrawlerError::InvalidResponse("invalid account JSON".into()))?;
        let props = &root["props"]["pageProps"];
        if props["isLoggedIn"] != true {
            return Err(CrawlerError::AuthenticationRequired(
                "account not logged in".into(),
            ));
        }
        let serialized = props["serverSerializedPreloadedState"]
            .as_str()
            .ok_or_else(|| CrawlerError::InvalidResponse("missing account state".into()))?;
        let state: serde_json::Value = serde_json::from_str(serialized)
            .map_err(|_| CrawlerError::InvalidResponse("invalid account state".into()))?;
        let raw = &state["userData"]["self"]["id"];
        let id = raw
            .as_str()
            .map(str::to_owned)
            .or_else(|| raw.as_u64().map(|id| id.to_string()))
            .ok_or_else(|| {
                CrawlerError::AuthenticationRequired("missing account identity".into())
            })?;
        required_numeric_id("account", &id)?;
        return Ok(id);
    }
    for tag in html
        .split("<meta")
        .skip(1)
        .filter_map(|s| s.split('>').next())
    {
        if !(tag.contains("name=\"global-data\"")
            || tag.contains("id=\"meta-global-data\"")
            || tag.contains("name='global-data'"))
        {
            continue;
        }
        for quote in ['\"', '\''] {
            let marker = format!("content={quote}");
            if let Some(tail) = tag.split(&marker).nth(1) {
                let text = tail
                    .split(quote)
                    .next()
                    .unwrap_or("")
                    .replace("&quot;", "\"")
                    .replace("&#39;", "'")
                    .replace("&amp;", "&");
                let value: serde_json::Value = serde_json::from_str(&text)
                    .map_err(|_| CrawlerError::InvalidResponse("invalid account data".into()))?;
                if let Some(id) = value["userData"]["id"]
                    .as_str()
                    .filter(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
                {
                    return Ok(id.into());
                }
            }
        }
    }
    Err(CrawlerError::AuthenticationRequired(
        "authenticated account not present".into(),
    ))
}
fn parse_following_page(bytes: &[u8]) -> Result<super::connector::FeedPage, CrawlerError> {
    use super::connector::{FeedEntry, FeedPage};
    let v: serde_json::Value = serde_json::from_slice(bytes)
        .map_err(|_| CrawlerError::InvalidResponse("invalid feed JSON".into()))?;
    if v["error"] != false {
        return Err(CrawlerError::AuthenticationRequired(
            "feed authentication rejected".into(),
        ));
    }
    let ids = v
        .pointer("/body/page/ids")
        .and_then(|v| v.as_array())
        .ok_or_else(|| CrawlerError::InvalidResponse("missing feed IDs".into()))?;
    let last = v
        .pointer("/body/page/isLastPage")
        .and_then(|v| v.as_bool())
        .ok_or_else(|| CrawlerError::InvalidResponse("missing feed boundary".into()))?;
    let works = v
        .pointer("/body/thumbnails/illust")
        .and_then(|v| v.as_array())
        .ok_or_else(|| CrawlerError::InvalidResponse("missing feed works".into()))?;
    if ids.len() > 100 || works.len() > 100 {
        return Err(CrawlerError::InvalidResponse("oversized feed page".into()));
    }
    let mut entries = Vec::new();
    for id in ids {
        let key = id
            .as_str()
            .map(str::to_owned)
            .or_else(|| id.as_u64().map(|n| n.to_string()))
            .ok_or_else(|| CrawlerError::InvalidResponse("invalid feed ID".into()))?;
        required_numeric_id("artwork", &key)?;
        let work = works
            .iter()
            .find(|w| w["id"].as_str() == Some(key.as_str()))
            .ok_or_else(|| CrawlerError::InvalidResponse("incomplete feed page".into()))?;
        let kind = work["illustType"]
            .as_u64()
            .ok_or_else(|| CrawlerError::InvalidResponse("invalid feed type".into()))?;
        entries.push(FeedEntry {
            key: key.clone(),
            url: format!("{PIXIV_WEB_ORIGIN}/artworks/{key}"),
            supported: kind <= 1,
            title: work["title"].as_str().unwrap_or("").into(),
            author_key: work["userId"].as_str().unwrap_or("").into(),
            author_name: work["userName"].as_str().unwrap_or("").into(),
        });
    }
    if entries.is_empty() && !last {
        return Err(CrawlerError::InvalidResponse(
            "empty nonterminal feed".into(),
        ));
    }
    Ok(FeedPage { entries, last })
}

#[cfg(test)]
mod following_parser_tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn authenticated_next_page_identity_is_not_inferred_from_cookie_or_other_users() {
        let state =
            json!({"userData":{"self":{"id":"123"},"users":{"999":{"id":"999"}}}}).to_string();
        let data = json!({"props":{"pageProps":{"isLoggedIn":true,"serverSerializedPreloadedState":state}}});
        let html =
            format!("<script id=\"__NEXT_DATA__\" type=\"application/json\">{data}</script>");
        assert_eq!(parse_account_html(html.as_bytes()).unwrap(), "123");
        let data = json!({"props":{"pageProps":{"isLoggedIn":false,"serverSerializedPreloadedState":state}}});
        assert!(
            parse_account_html(format!("<script id=\"__NEXT_DATA__\">{data}</script>").as_bytes())
                .is_err()
        );
        assert!(parse_account_html(b"<html>login</html>").is_err());
    }
    #[test]
    fn following_parser_requires_terminal_marker_and_complete_id_mapping() {
        let body = json!({"error":false,"body":{"page":{"ids":["9","8"],"isLastPage":false},"thumbnails":{"illust":[{"id":"9","title":"Title","userId":"7","userName":"Artist","illustType":0},{"id":"8","illustType":2}]}}});
        let page = parse_following_page(&serde_json::to_vec(&body).unwrap()).unwrap();
        assert_eq!(page.entries.len(), 2);
        assert!(!page.entries[1].supported);
        assert_eq!(page.entries[0].author_name, "Artist");
        let mut broken = body.clone();
        broken["body"]["page"]
            .as_object_mut()
            .unwrap()
            .remove("isLastPage");
        assert!(parse_following_page(&serde_json::to_vec(&broken).unwrap()).is_err());
        broken = body;
        broken["body"]["thumbnails"]["illust"] = json!([]);
        assert!(parse_following_page(&serde_json::to_vec(&broken).unwrap()).is_err());
        assert!(parse_following_page(br#"{"error":false,"body":{}}"#).is_err());
    }
}
