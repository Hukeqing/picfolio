//! Public Bilibili dynamic attachments and original CDN images.
use super::{
    CrawlerError, HttpResponse,
    connector::{Content, FeedPage, ProviderDescriptor, SourceConnector},
    transport::{crawler_client, send_bounded},
};
use reqwest::{
    Url,
    header::{ACCEPT, REFERER, USER_AGENT},
};
use serde::Deserialize;

const API: &str = "https://api.bilibili.com/x/polymer/web-dynamic/v1/detail";
const CDN: &str = "https://i0.hdslb.com";
const ALBUM_CDN: &str = "https://album.biliimg.com";
const REFERER_URL: &str = "https://www.bilibili.com/";
const JSON_LIMIT: usize = 2 * 1024 * 1024;
const IMAGE_LIMIT: usize = 50 * 1024 * 1024;
const IMAGE_KEY_PREFIX: &str = "image:";

pub struct BilibiliConnector;

pub(crate) fn manual_source(url: &Url) -> Option<(String, String)> {
    if image_origin(url.host_str()).is_some() {
        let url = original_image_url(url).ok()?;
        // Keep existing hdslb keys stable and retain the separate album origin.
        let source = url.as_str().strip_prefix(CDN).unwrap_or(url.as_str());
        let key = format!("{IMAGE_KEY_PREFIX}{source}");
        return Some((key, url.into()));
    }
    if url.scheme() != "https" {
        return None;
    }
    let parts: Vec<_> = url.path_segments()?.collect();
    let id = match (url.host_str(), parts.as_slice()) {
        (Some("t.bilibili.com"), [id] | [id, ""]) => id,
        (Some("www.bilibili.com" | "bilibili.com"), ["opus", id] | ["opus", id, ""]) => id,
        _ => return None,
    };
    let id = dynamic_id(id)?;
    Some((id.to_string(), format!("https://t.bilibili.com/{id}")))
}

pub(crate) fn is_image_key(key: &str) -> bool {
    key.starts_with(IMAGE_KEY_PREFIX)
}

fn dynamic_id(input: &str) -> Option<u64> {
    if input.is_empty() || input.len() > 20 || !input.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    input.parse::<u64>().ok().filter(|id| *id > 0)
}

fn image_origin(host: Option<&str>) -> Option<&'static str> {
    match host {
        Some("i0.hdslb.com" | "i1.hdslb.com" | "i2.hdslb.com") => Some(CDN),
        Some("album.biliimg.com") => Some(ALBUM_CDN),
        _ => None,
    }
}

fn original_path(url: &Url) -> &str {
    // Bilibili appends its CDN resize/format instructions after '@'.
    url.path()
        .split_once('@')
        .map_or(url.path(), |(path, _)| path)
}

fn original_image_url(url: &Url) -> Result<Url, CrawlerError> {
    let invalid = || CrawlerError::UnsafeMediaUrl("unexpected Bilibili image URL".into());
    let origin = image_origin(url.host_str()).ok_or_else(invalid)?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
        || url.port().is_some()
    {
        return Err(invalid());
    }
    let path = original_path(url);
    let parts: Vec<_> = path.split('/').collect();
    let ["", "bfs", "new_dyn" | "album" | "article", filename] = parts.as_slice() else {
        return Err(invalid());
    };
    let (stem, extension) = filename.rsplit_once('.').ok_or_else(invalid)?;
    if stem.is_empty()
        || stem.len() > 128
        || !stem
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
        || !matches!(
            extension.to_ascii_lowercase().as_str(),
            "png" | "jpg" | "jpeg" | "webp" | "avif"
        )
    {
        return Err(invalid());
    }
    Url::parse(&format!("{origin}{path}")).map_err(|_| invalid())
}

fn parse_image_url(input: &str) -> Result<Url, CrawlerError> {
    if input.starts_with("//") {
        Url::parse(&format!("https:{input}"))
    } else {
        Url::parse(input)
    }
    .map_err(|_| CrawlerError::UnsafeMediaUrl("invalid Bilibili image URL".into()))
}

fn static_attachment_url(input: &str) -> Result<Option<Url>, CrawlerError> {
    let url = parse_image_url(input)?;
    if original_path(&url)
        .rsplit_once('.')
        .is_some_and(|(_, ext)| ext.eq_ignore_ascii_case("gif"))
    {
        return Ok(None);
    }
    original_image_url(&url).map(Some)
}

impl SourceConnector for BilibiliConnector {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            key: "bilibili".into(),
            label: "B 站".into(),
        }
    }

    fn account(&self, _: &str) -> Result<String, CrawlerError> {
        Err(CrawlerError::InvalidResponse(
            "Bilibili uses anonymous content lookup".into(),
        ))
    }

    fn following(&self, _: usize, _: &str) -> Result<FeedPage, CrawlerError> {
        Err(CrawlerError::InvalidResponse(
            "Bilibili following feed is unsupported".into(),
        ))
    }

    fn content(&self, key: &str, _: Option<&str>) -> Result<Content, CrawlerError> {
        if let Some(source) = key.strip_prefix(IMAGE_KEY_PREFIX) {
            let url = if source.starts_with('/') {
                parse_image_url(&format!("{CDN}{source}"))?
            } else {
                parse_image_url(source)?
            };
            let url = original_image_url(&url)?;
            let title = url
                .path_segments()
                .and_then(|mut parts| parts.next_back())
                .unwrap_or_default()
                .to_owned();
            return Ok(Content {
                title,
                author_key: String::new(),
                author_name: None,
                published_at: None,
                tags: Vec::new(),
                media: vec![url.into()],
            });
        }
        let id = dynamic_id(key)
            .ok_or_else(|| CrawlerError::InvalidResponse("invalid Bilibili dynamic ID".into()))?;
        let request = crawler_client()?
            .get(format!("{API}?id={id}"))
            .header(USER_AGENT, "Mozilla/5.0")
            .header(REFERER, REFERER_URL)
            .header(ACCEPT, "application/json");
        let response = send_bounded(request, JSON_LIMIT)?;
        if response.status != 200 {
            return Err(CrawlerError::UpstreamStatus(response.status));
        }
        parse_dynamic(key, &response.body)
    }

    fn download(&self, url: &str, _: Option<&str>) -> Result<HttpResponse, CrawlerError> {
        let request = crawler_client()?
            .get(original_image_url(&parse_image_url(url)?)?)
            .header(USER_AGENT, "Mozilla/5.0")
            .header(REFERER, REFERER_URL);
        let response = send_bounded(request, IMAGE_LIMIT)?;
        if response.status != 200 {
            return Err(CrawlerError::UpstreamStatus(response.status));
        }
        Ok(response)
    }
}

#[derive(Deserialize)]
struct DynamicResponse {
    code: i32,
    data: Option<DynamicData>,
}

#[derive(Deserialize)]
struct DynamicData {
    item: Option<Dynamic>,
}

#[derive(Deserialize)]
struct Dynamic {
    id_str: String,
    visible: bool,
    modules: Modules,
}

#[derive(Deserialize)]
struct Modules {
    module_author: Option<Author>,
    module_dynamic: Option<DynamicContent>,
}

#[derive(Deserialize)]
struct Author {
    mid: NumberOrString,
    name: String,
    pub_ts: NumberOrString,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum NumberOrString {
    Number(u64),
    String(String),
}

impl NumberOrString {
    fn value(&self) -> Option<u64> {
        match self {
            Self::Number(value) => Some(*value),
            Self::String(value) => value.parse().ok(),
        }
    }
}

#[derive(Deserialize)]
struct DynamicContent {
    desc: Option<Text>,
    major: Option<Major>,
}

#[derive(Deserialize)]
struct Text {
    text: String,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum Major {
    #[serde(rename = "MAJOR_TYPE_DRAW")]
    Draw { draw: Draw },
    #[serde(rename = "MAJOR_TYPE_OPUS")]
    Opus { opus: Opus },
    #[serde(other)]
    Other,
}

#[derive(Deserialize)]
struct Draw {
    items: Vec<DrawImage>,
}

#[derive(Deserialize)]
struct DrawImage {
    src: String,
}

#[derive(Deserialize)]
struct Opus {
    #[serde(default)]
    pics: Vec<OpusImage>,
    title: Option<String>,
    summary: Option<Text>,
}

#[derive(Deserialize)]
struct OpusImage {
    url: String,
}

fn parse_dynamic(key: &str, bytes: &[u8]) -> Result<Content, CrawlerError> {
    let invalid = || CrawlerError::InvalidResponse("invalid Bilibili dynamic data".into());
    let response: DynamicResponse = serde_json::from_slice(bytes).map_err(|_| invalid())?;
    match response.code {
        0 => {}
        -101 => return Err(CrawlerError::UpstreamStatus(401)),
        -352 | -412 => return Err(CrawlerError::UpstreamStatus(403)),
        -404 => return Err(CrawlerError::UpstreamStatus(404)),
        -509 => return Err(CrawlerError::UpstreamStatus(429)),
        _ => return Err(invalid()),
    }
    let dynamic = response
        .data
        .and_then(|data| data.item)
        .ok_or(CrawlerError::UpstreamStatus(404))?;
    if dynamic.id_str != key {
        return Err(invalid());
    }
    if !dynamic.visible {
        return Err(CrawlerError::UpstreamStatus(404));
    }
    let entry = dynamic
        .modules
        .module_dynamic
        .ok_or(CrawlerError::NoSupportedMedia)?;
    let description = entry.desc.map(|desc| desc.text);
    let (title, images): (Option<String>, Vec<String>) = match entry.major {
        Some(Major::Draw { draw }) => (
            description,
            draw.items.into_iter().map(|image| image.src).collect(),
        ),
        Some(Major::Opus { opus }) => (
            opus.title
                .filter(|title| !title.trim().is_empty())
                .or_else(|| opus.summary.map(|summary| summary.text))
                .or(description),
            opus.pics.into_iter().map(|image| image.url).collect(),
        ),
        _ => return Err(CrawlerError::NoSupportedMedia),
    };
    let media = images
        .into_iter()
        .filter_map(|image| static_attachment_url(&image).transpose())
        .map(|url| url.map(Url::into))
        .collect::<Result<Vec<_>, _>>()?;
    if media.is_empty() {
        return Err(CrawlerError::NoSupportedMedia);
    }
    let author = dynamic.modules.module_author.ok_or_else(invalid)?;
    let author_key = author.mid.value().ok_or_else(invalid)?.to_string();
    let published_at = author
        .pub_ts
        .value()
        .and_then(|ts| i64::try_from(ts).ok())
        .filter(|ts| *ts > 0)
        .ok_or_else(invalid)?;
    Ok(Content {
        title: title
            .filter(|title| !title.trim().is_empty())
            .unwrap_or_else(|| format!("B 站动态 {key}")),
        author_key,
        author_name: Some(author.name),
        published_at: Some(published_at),
        tags: Vec::new(),
        media,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    fn dynamic(major: Value) -> Value {
        json!({
            "code": 0,
            "data": {"item": {
                "id_str": "42",
                "visible": true,
                "orig": {"modules": {"module_dynamic": {"major": {
                    "type": "MAJOR_TYPE_DRAW",
                    "draw": {"items": [{"src": "https://i0.hdslb.com/bfs/new_dyn/repost.png"}]}
                }}}},
                "modules": {
                    "module_author": {"mid": 7, "name": "作者", "pub_ts": "12345"},
                    "module_dynamic": {"desc": {"text": "标题"}, "major": major}
                }
            }}
        })
    }

    #[test]
    fn parses_draw_and_opus_static_attachments_with_author() {
        let draw = dynamic(json!({
            "type": "MAJOR_TYPE_DRAW",
            "draw": {"items": [
                {"src": "http://i1.hdslb.com/bfs/new_dyn/first.png@640w.webp"},
                {"src": "https://i0.hdslb.com/bfs/new_dyn/motion.GIF@480w.webp"},
                {"src": "https://album.biliimg.com/bfs/album/last.jpg?preview=1"}
            ]}
        }));
        let parsed = parse_dynamic("42", draw.to_string().as_bytes()).unwrap();
        assert_eq!(parsed.published_at, Some(12345));
        assert_eq!(parsed.author_name.as_deref(), Some("作者"));
        assert_eq!(parsed.author_key, "7");
        assert_eq!(parsed.title, "标题");
        assert_eq!(
            parsed.media,
            [
                "https://i0.hdslb.com/bfs/new_dyn/first.png",
                "https://album.biliimg.com/bfs/album/last.jpg",
            ]
        );

        let opus = dynamic(json!({
            "type": "MAJOR_TYPE_OPUS",
            "opus": {"title": "", "summary": {"text": "图文正文"},
                "pics": [
                    {"url": "//i2.hdslb.com/bfs/article/motion.gif"},
                    {"url": "//i2.hdslb.com/bfs/article/opus.png"}
                ]}
        }));
        let parsed = parse_dynamic("42", opus.to_string().as_bytes()).unwrap();
        assert_eq!(parsed.title, "图文正文");
        assert_eq!(parsed.media, ["https://i0.hdslb.com/bfs/article/opus.png"]);
    }

    #[test]
    fn rejects_hidden_dynamics_reposts_and_untrusted_image_addresses() {
        let mut hidden = dynamic(json!(null));
        hidden["data"]["item"]["visible"] = json!(false);
        assert!(matches!(
            parse_dynamic("42", hidden.to_string().as_bytes()),
            Err(CrawlerError::UpstreamStatus(404))
        ));
        assert!(matches!(
            parse_dynamic("42", dynamic(json!(null)).to_string().as_bytes()),
            Err(CrawlerError::NoSupportedMedia)
        ));
        for url in [
            "https://i0.hdslb.com.evil.test/bfs/new_dyn/first.png",
            "https://album.biliimg.com.evil.test/bfs/new_dyn/first.png",
            "https://i0.hdslb.com/bfs/face/avatar.png",
            "https://i0.hdslb.com/bfs/new_dyn/first.gif",
            "http://user@i0.hdslb.com/bfs/new_dyn/first.png",
        ] {
            assert!(
                parse_image_url(url)
                    .and_then(|url| original_image_url(&url))
                    .is_err(),
                "{url}"
            );
        }
    }

    #[test]
    fn gif_only_dynamic_has_no_supported_media() {
        let draw = dynamic(json!({
            "type": "MAJOR_TYPE_DRAW",
            "draw": {"items": [{"src": "https://album.biliimg.com/bfs/new_dyn/motion.gif@480w.webp"}]}
        }));
        assert!(matches!(
            parse_dynamic("42", draw.to_string().as_bytes()),
            Err(CrawlerError::NoSupportedMedia)
        ));
    }

    #[test]
    fn image_link_resolves_without_claiming_an_author_or_publish_time() {
        let url =
            Url::parse("http://i2.hdslb.com/bfs/new_dyn/sample.png@640w.webp?q=preview").unwrap();
        let (key, canonical_url) = manual_source(&url).unwrap();
        assert_eq!(key, "image:/bfs/new_dyn/sample.png");
        let resolved = BilibiliConnector.content(&key, None).unwrap();
        assert_eq!(resolved.published_at, None);
        assert_eq!(resolved.author_name, None);
        assert!(resolved.author_key.is_empty());
        assert_eq!(resolved.media, [canonical_url]);

        let album = Url::parse("http://album.biliimg.com/bfs/album/same.png@640w.webp").unwrap();
        let (key, canonical_url) = manual_source(&album).unwrap();
        assert_eq!(
            canonical_url,
            "https://album.biliimg.com/bfs/album/same.png"
        );
        let resolved = BilibiliConnector.content(&key, None).unwrap();
        assert_eq!(resolved.media, [canonical_url]);
    }
}
