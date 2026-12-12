//! Platform policy only: authentication, feed, parsing and safe media requests.
use super::{
    CrawlerError, HttpResponse,
    pixiv::PixivCrawler,
    transport::{PixivHttpTransport, PixivSessionCookie},
};
use serde::{Deserialize, Serialize};
#[derive(Clone, Serialize)]
pub struct ProviderDescriptor {
    pub key: String,
    pub label: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct FeedEntry {
    pub key: String,
    pub url: String,
    pub title: String,
    pub author_key: String,
    pub author_name: String,
    pub supported: bool,
}
#[derive(Clone, Debug)]
pub struct FeedPage {
    pub entries: Vec<FeedEntry>,
    pub last: bool,
}
#[derive(Clone, Debug)]
pub struct Content {
    pub title: String,
    pub author_key: String,
    pub author_name: Option<String>,
    pub published_at: Option<i64>,
    pub tags: Vec<String>,
    pub media: Vec<String>,
}
pub trait SourceConnector: Send + Sync {
    fn descriptor(&self) -> ProviderDescriptor;
    fn account(&self, credential: &str) -> Result<String, CrawlerError>;
    fn following(&self, page: usize, credential: &str) -> Result<FeedPage, CrawlerError>;
    fn content(&self, key: &str, credential: Option<&str>) -> Result<Content, CrawlerError>;
    fn download(&self, url: &str, credential: Option<&str>) -> Result<HttpResponse, CrawlerError>;
}
pub struct PixivConnector;
fn crawler(credential: Option<&str>) -> Result<PixivCrawler<PixivHttpTransport>, CrawlerError> {
    let token =
        credential.ok_or_else(|| CrawlerError::AuthenticationRequired("session missing".into()))?;
    Ok(PixivCrawler::new(PixivHttpTransport::authenticated(
        PixivSessionCookie::from_header(token.into())?,
    )?))
}
impl SourceConnector for PixivConnector {
    fn descriptor(&self) -> ProviderDescriptor {
        ProviderDescriptor {
            key: "pixiv".into(),
            label: "Pixiv".into(),
        }
    }
    fn account(&self, credential: &str) -> Result<String, CrawlerError> {
        crawler(Some(credential))?.following_account()
    }
    fn following(&self, page: usize, credential: &str) -> Result<FeedPage, CrawlerError> {
        crawler(Some(credential))?.following_page(page)
    }
    fn content(&self, key: &str, credential: Option<&str>) -> Result<Content, CrawlerError> {
        let w = crawler(credential)?.fetch_artwork(key)?;
        Ok(Content {
            title: w.title,
            author_key: w.user_id,
            author_name: w.user_name,
            published_at: w.published_at,
            tags: w.tags,
            media: w.media.into_iter().map(|m| m.original_url).collect(),
        })
    }
    fn download(&self, url: &str, credential: Option<&str>) -> Result<HttpResponse, CrawlerError> {
        crawler(credential)?.download_media_url(url)
    }
}
