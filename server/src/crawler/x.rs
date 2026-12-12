//! Anonymous static images from a single public X post.
use super::{
    CrawlerError, HttpResponse,
    connector::{Content, FeedPage, ProviderDescriptor, SourceConnector},
    transport::{crawler_client, send_bounded},
};
use reqwest::Url;
use reqwest::header::{ACCEPT, USER_AGENT};
use serde::Deserialize;

const API: &str = "https://api.fxtwitter.com/2/status";
const JSON_LIMIT: usize = 2 * 1024 * 1024;
const IMAGE_LIMIT: usize = 50 * 1024 * 1024;

pub struct XConnector;

pub(crate) fn manual_source(url: &Url) -> Option<(String, String)> {
    let parts: Vec<_> = url
        .path_segments()?
        .filter(|part| !part.is_empty())
        .collect();
    let id = match parts.as_slice() {
        ["i", "web", "status", id, tail @ ..] | [_, "status", id, tail @ ..]
            if matches!(tail, [] | ["photo", "1" | "2" | "3" | "4"]) =>
        {
            *id
        }
        _ => return None,
    };
    if id.len() > 20 || !id.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let id = id.parse::<u64>().ok().filter(|id| *id > 0)?.to_string();
    Some((id.clone(), format!("https://x.com/i/web/status/{id}")))
}

impl SourceConnector for XConnector {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            key: "x".into(),
            label: "X".into(),
        }
    }

    fn account(&self, _: &str) -> Result<String, CrawlerError> {
        Err(CrawlerError::InvalidResponse(
            "X uses anonymous post lookup".into(),
        ))
    }

    fn following(&self, _: usize, _: &str) -> Result<FeedPage, CrawlerError> {
        Err(CrawlerError::InvalidResponse(
            "X discovery is unsupported".into(),
        ))
    }

    fn content(&self, key: &str, _: Option<&str>) -> Result<Content, CrawlerError> {
        if key.is_empty() || key.len() > 20 || !key.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(CrawlerError::InvalidResponse("invalid X post ID".into()));
        }
        let request = crawler_client()?
            .get(format!("{API}/{key}"))
            .header(USER_AGENT, "Picfolio")
            .header(ACCEPT, "application/json");
        let response = send_bounded(request, JSON_LIMIT)?;
        if response.status != 200 {
            return Err(CrawlerError::UpstreamStatus(response.status));
        }
        parse_post(key, &response.body)
    }

    fn download(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, CrawlerError> {
        let request = crawler_client()?
            .get(image_url(url)?)
            .header(USER_AGENT, "Picfolio");
        let response = send_bounded(request, IMAGE_LIMIT)?;
        if response.status != 200 {
            return Err(CrawlerError::UpstreamStatus(response.status));
        }
        Ok(response)
    }
}

#[derive(Deserialize)]
struct PostResponse {
    code: u16,
    status: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct Post {
    id: String,
    text: String,
    author: Author,
    created_timestamp: i64,
    #[serde(default)]
    media: Option<Media>,
}

#[derive(Deserialize)]
struct Author {
    id: String,
    name: String,
    protected: bool,
}

#[derive(Default, Deserialize)]
struct Media {
    #[serde(default)]
    photos: Vec<Photo>,
}

#[derive(Deserialize)]
struct Photo {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

fn parse_post(key: &str, bytes: &[u8]) -> Result<Content, CrawlerError> {
    let invalid = |_| CrawlerError::InvalidResponse("invalid X post data".into());
    let response: PostResponse = serde_json::from_slice(bytes).map_err(invalid)?;
    if response.code != 200 {
        return Err(CrawlerError::UpstreamStatus(response.code));
    }
    let status = response.status.ok_or(CrawlerError::UpstreamStatus(404))?;
    if status.get("type").and_then(serde_json::Value::as_str) == Some("tombstone") {
        return Err(CrawlerError::UpstreamStatus(404));
    }
    let post: Post = serde_json::from_value(status).map_err(invalid)?;
    if post.id != key {
        return Err(CrawlerError::InvalidResponse("X post ID mismatch".into()));
    }
    if post.author.protected {
        return Err(CrawlerError::UpstreamStatus(401));
    }
    let media = post
        .media
        .unwrap_or_default()
        .photos
        .iter()
        .filter(|photo| photo.kind == "photo")
        .map(|photo| image_url(&photo.url).map(|url| url.to_string()))
        .collect::<Result<Vec<_>, _>>()?;
    if media.is_empty() {
        return Err(CrawlerError::NoSupportedMedia);
    }
    Ok(Content {
        title: post.text,
        author_key: post.author.id,
        author_name: Some(post.author.name),
        published_at: Some(post.created_timestamp),
        tags: Vec::new(),
        media,
    })
}

fn image_url(input: &str) -> Result<Url, CrawlerError> {
    let invalid = || CrawlerError::UnsafeMediaUrl("unexpected X image URL".into());
    let mut url = Url::parse(input).map_err(|_| invalid())?;
    let Some(image) = url.path().strip_prefix("/media/") else {
        return Err(invalid());
    };
    if url.scheme() != "https"
        || url.host_str() != Some("pbs.twimg.com")
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || image.is_empty()
        || !image
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
    {
        return Err(invalid());
    }
    let format = url
        .query_pairs()
        .find(|(key, _)| key == "format")
        .map(|(_, value)| value.into_owned());
    url.set_fragment(None);
    url.set_query(None);
    let mut query = url.query_pairs_mut();
    if let Some(format) = format {
        query.append_pair("format", &format);
    }
    query.append_pair("name", "orig");
    drop(query);
    Ok(url)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn post(photos: serde_json::Value) -> serde_json::Value {
        json!({
            "code": 200,
            "status": {
                "type": "status", "id": "42", "text": "Fixture", "created_timestamp": 100,
                "author": { "id": "7", "name": "Author", "protected": false },
                "media": { "photos": photos },
                "quote": { "media": { "photos": [{"type": "photo", "url": "https://pbs.twimg.com/media/quoted.jpg"}] } }
            }
        })
    }

    #[test]
    fn parses_only_direct_static_images_in_order_and_prefers_original_size() {
        let body = post(json!([
            { "type": "photo", "url": "https://pbs.twimg.com/media/first?format=jpg&name=small" },
            { "type": "gif", "url": "https://pbs.twimg.com/media/motion.jpg" },
            { "type": "photo", "url": "https://pbs.twimg.com/media/last.png" }
        ]));
        let parsed = parse_post("42", body.to_string().as_bytes()).unwrap();
        assert_eq!(parsed.author_key, "7");
        assert_eq!(
            parsed.media,
            [
                "https://pbs.twimg.com/media/first?format=jpg&name=orig",
                "https://pbs.twimg.com/media/last.png?name=orig",
            ]
        );
        assert!(matches!(
            parse_post("43", body.to_string().as_bytes()),
            Err(CrawlerError::InvalidResponse(_))
        ));
        assert!(matches!(
            parse_post("42", post(json!([])).to_string().as_bytes()),
            Err(CrawlerError::NoSupportedMedia)
        ));
        assert!(matches!(
            parse_post("42", br#"{"code":429}"#),
            Err(CrawlerError::UpstreamStatus(429))
        ));
    }

    #[test]
    fn media_requests_accept_only_https_x_image_paths() {
        for url in [
            "http://pbs.twimg.com/media/photo.jpg",
            "https://pbs.twimg.com.evil.test/media/photo.jpg",
            "https://pbs.twimg.com:8000/media/photo.jpg",
            "https://user@pbs.twimg.com/media/photo.jpg",
            "https://pbs.twimg.com/profile_images/photo.jpg",
        ] {
            assert!(image_url(url).is_err(), "{url}");
        }
    }

    #[test]
    fn rejects_protected_posts_before_reading_media_urls() {
        let mut body = post(json!([]));
        body["status"]["author"]["protected"] = json!(true);
        assert!(matches!(
            parse_post("42", body.to_string().as_bytes()),
            Err(CrawlerError::UpstreamStatus(401))
        ));
    }
}
