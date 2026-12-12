//! Provider boundary for outbound delivery. Progress and retries belong to the event runtime.
use super::media::MediaFile;
use super::{SendRequest, bad};
use crate::common::response::KError;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::HashMap, future::Future, pin::Pin, sync::Arc};
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct MediaItem {
    pub id: i64,
    pub hash: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub(super) struct Part {
    pub method: String,
    #[serde(default)]
    pub text: String,
    pub state: String,
    pub message_id: Option<String>,
    #[serde(default)]
    pub message_ids: Vec<String>,
    #[serde(default)]
    pub media: Vec<MediaItem>,
}
#[derive(Default, Serialize, Deserialize)]
pub(super) struct Progress {
    pub parts: Vec<Part>,
    pub index: usize,
}

pub(super) struct Target<'a> {
    pub chat_id: &'a str,
    pub thread_id: &'a str,
}
pub(super) struct PreparedDelivery {
    pub parameters: Value,
    pub files: Vec<MediaFile>,
}
pub(super) type DeliveryFuture<'a> =
    Pin<Box<dyn Future<Output = Result<Vec<String>, DeliveryError>> + Send + 'a>>;
#[derive(Clone, Debug)]
pub struct DeliveryError {
    pub code: &'static str,
    pub retry_after: Option<i64>,
    pub unknown: bool,
}
impl DeliveryError {
    pub fn local(code: &'static str) -> Self {
        Self {
            code,
            retry_after: None,
            unknown: false,
        }
    }
}
pub(super) trait DeliveryAdapter: Send + Sync {
    fn provider(&self) -> &'static str;
    fn plan(&self, request: &SendRequest, media: &[MediaItem]) -> Result<Vec<Part>, KError>;
    fn prepare(
        &self,
        request: &SendRequest,
        part: &Part,
        target: Target<'_>,
        files: Vec<MediaFile>,
    ) -> Result<PreparedDelivery, KError>;
    fn send<'a>(
        &'a self,
        credentials: &'a str,
        part: &'a Part,
        prepared: PreparedDelivery,
    ) -> DeliveryFuture<'a>;
    fn media_items(&self, _request: &SendRequest, part: &Part) -> Result<Vec<MediaItem>, KError> {
        Ok(part.media.clone())
    }
    fn cooldown_ms(&self) -> (i64, i64);
}
pub(super) struct AdapterRegistry {
    adapters: HashMap<&'static str, Arc<dyn DeliveryAdapter>>,
}
impl AdapterRegistry {
    pub fn new(
        adapters: impl IntoIterator<Item = Arc<dyn DeliveryAdapter>>,
    ) -> Result<Self, KError> {
        let mut entries = HashMap::new();
        for adapter in adapters {
            if entries.insert(adapter.provider(), adapter).is_some() {
                return Err(bad("重复的渠道适配器"));
            }
        }
        Ok(Self { adapters: entries })
    }
    pub fn get(&self, provider: &str) -> Result<&dyn DeliveryAdapter, KError> {
        self.adapters
            .get(provider)
            .map(AsRef::as_ref)
            .ok_or_else(|| bad("渠道适配器未注册"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    struct FakeAdapter {
        provider: &'static str,
        batch_size: usize,
    }
    impl DeliveryAdapter for FakeAdapter {
        fn provider(&self) -> &'static str {
            self.provider
        }
        fn plan(&self, request: &SendRequest, media: &[MediaItem]) -> Result<Vec<Part>, KError> {
            Ok(media
                .chunks(self.batch_size)
                .map(|items| Part {
                    method: format!("{}_album", self.provider),
                    text: request.text.clone(),
                    state: "pending".into(),
                    message_id: None,
                    message_ids: Vec::new(),
                    media: items.to_vec(),
                })
                .collect())
        }
        fn prepare(
            &self,
            _: &SendRequest,
            part: &Part,
            target: Target<'_>,
            files: Vec<MediaFile>,
        ) -> Result<PreparedDelivery, KError> {
            Ok(PreparedDelivery {
                parameters: json!({"destination":target.chat_id,"operation":part.method}),
                files,
            })
        }
        fn send<'a>(
            &'a self,
            _: &'a str,
            part: &'a Part,
            prepared: PreparedDelivery,
        ) -> DeliveryFuture<'a> {
            Box::pin(async move {
                assert_eq!(
                    prepared.parameters["operation"],
                    format!("{}_album", self.provider)
                );
                assert_eq!(prepared.parameters["destination"], "external-group");
                Ok(part
                    .media
                    .iter()
                    .map(|item| format!("{}:{}", self.provider, item.id))
                    .collect())
            })
        }
        fn cooldown_ms(&self) -> (i64, i64) {
            (0, 0)
        }
    }
    fn request() -> SendRequest {
        SendRequest {
            channel_id: 1,
            room_id: Some(1),
            subscription_id: Some(1),
            revision: Some(1),
            item_id: Some(41),
            item_hash: Some("cover".into()),
            chat_id: "external-group".into(),
            thread_id: String::new(),
            text: "#差分".into(),
            media_mode: "preview".into(),
            purpose: "distribution".into(),
            sender_user_id: None,
        }
    }
    #[actix_web::test]
    async fn registered_providers_plan_and_deliver_without_telegram_shapes() {
        let adapters: Vec<Arc<dyn DeliveryAdapter>> = vec![
            Arc::new(FakeAdapter {
                provider: "fake_one",
                batch_size: 2,
            }),
            Arc::new(FakeAdapter {
                provider: "fake_two",
                batch_size: 3,
            }),
        ];
        let registry = AdapterRegistry::new(adapters).unwrap();
        let media: Vec<_> = (41..44)
            .map(|id| MediaItem {
                id,
                hash: format!("hash{id}"),
            })
            .collect();
        for (provider, count) in [("fake_one", 2), ("fake_two", 1)] {
            let adapter = registry.get(provider).unwrap();
            let request = request();
            let parts = adapter.plan(&request, &media).unwrap();
            assert_eq!(parts.len(), count);
            assert_eq!(
                parts
                    .iter()
                    .flat_map(|part| &part.media)
                    .map(|item| item.id)
                    .collect::<Vec<_>>(),
                vec![41, 42, 43]
            );
            let mut receipts = Vec::new();
            for part in &parts {
                let prepared = adapter
                    .prepare(
                        &request,
                        part,
                        Target {
                            chat_id: &request.chat_id,
                            thread_id: "",
                        },
                        Vec::new(),
                    )
                    .unwrap();
                receipts.extend(adapter.send("credentials", part, prepared).await.unwrap());
            }
            assert_eq!(
                receipts,
                vec![
                    format!("{provider}:41"),
                    format!("{provider}:42"),
                    format!("{provider}:43")
                ]
            );
        }
        assert!(registry.get("telegram").is_err());
        assert!(registry.get("unregistered").is_err());
    }
    #[test]
    fn rejects_duplicate_providers_and_reads_legacy_progress() {
        let adapter = Arc::new(FakeAdapter {
            provider: "fake",
            batch_size: 2,
        }) as Arc<dyn DeliveryAdapter>;
        assert!(AdapterRegistry::new([adapter.clone(), adapter]).is_err());
        let progress: Progress = serde_json::from_value(json!({"index":1,"parts":[{"method":"sendPhoto","text":"old","state":"confirmed","message_id":"123"}]})).unwrap();
        assert_eq!(progress.index, 1);
        assert_eq!(progress.parts[0].message_id.as_deref(), Some("123"));
        assert!(progress.parts[0].media.is_empty());
        assert!(progress.parts[0].message_ids.is_empty());
    }
}
