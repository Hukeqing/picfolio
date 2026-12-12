//! Telegram-specific message limits, API shapes and receipt decoding.
use super::delivery::*;
use super::media::MediaFile;
use super::{
    SendRequest, bad, id_string,
    telegram::{Telegram, Upload},
};
use crate::common::response::KError;
use serde_json::json;
use std::sync::Arc;
pub(super) struct TelegramDelivery {
    api: Arc<dyn Telegram>,
}
impl TelegramDelivery {
    pub fn new(api: Arc<dyn Telegram>) -> Self {
        Self { api }
    }
}
impl DeliveryAdapter for TelegramDelivery {
    fn provider(&self) -> &'static str {
        "telegram"
    }
    fn plan(&self, r: &SendRequest, media: &[MediaItem]) -> Result<Vec<Part>, KError> {
        let caption = r.text.chars().count() <= 1024;
        let mut parts = Vec::new();
        for (batch, media) in media.chunks(10).enumerate() {
            parts.push(Part {
                method: if media.len() > 1 {
                    "sendMediaGroup"
                } else if r.media_mode == "original" {
                    "sendDocument"
                } else {
                    "sendPhoto"
                }
                .into(),
                text: if caption && batch == 0 {
                    r.text.clone()
                } else {
                    String::new()
                },
                state: "pending".into(),
                message_id: None,
                message_ids: Vec::new(),
                media: media.to_vec(),
            });
        }
        if media.is_empty() || !caption {
            let chars: Vec<_> = r.text.chars().collect();
            for chunk in chars.chunks(4000) {
                parts.push(Part {
                    method: "sendMessage".into(),
                    text: chunk.iter().collect(),
                    state: "pending".into(),
                    message_id: None,
                    message_ids: Vec::new(),
                    media: Vec::new(),
                });
            }
        }
        if parts.is_empty() || parts.len() > 8 {
            return Err(bad("消息超过Telegram发送步骤限制"));
        }
        Ok(parts)
    }
    fn media_items(&self, r: &SendRequest, part: &Part) -> Result<Vec<MediaItem>, KError> {
        if part.media.is_empty() && matches!(part.method.as_str(), "sendPhoto" | "sendDocument") {
            // Compatibility with previously persisted single-image steps.
            return Ok(vec![MediaItem {
                id: r.item_id.ok_or_else(|| bad("no image"))?,
                hash: r.item_hash.clone().ok_or_else(|| bad("no image hash"))?,
            }]);
        }
        Ok(part.media.clone())
    }
    fn prepare(
        &self,
        r: &SendRequest,
        part: &Part,
        target: Target<'_>,
        files: Vec<MediaFile>,
    ) -> Result<PreparedDelivery, KError> {
        let mut parameters = json!({"chat_id": target.chat_id});
        if !target.thread_id.is_empty() {
            parameters["message_thread_id"] = json!(
                target
                    .thread_id
                    .parse::<i64>()
                    .map_err(|_| bad("invalid topic"))?
            );
        }
        if part.method == "sendMessage" {
            parameters["text"] = json!(part.text);
            parameters["link_preview_options"] = json!({"is_disabled":true});
        } else if part.method == "sendMediaGroup" {
            if !(2..=10).contains(&files.len()) {
                return Err(bad("invalid album"));
            }
            parameters["media"] = json!(files.iter().enumerate().map(|(i, _)| {
                let mut entry = json!({"type":if r.media_mode=="original" {"document"} else {"photo"}, "media":format!("attach://media{i}")});
                if i==0 { entry["caption"] = json!(part.text); } entry
            }).collect::<Vec<_>>());
        } else if matches!(part.method.as_str(), "sendPhoto" | "sendDocument") {
            if files.len() != 1 {
                return Err(bad("invalid single image"));
            }
            parameters["caption"] = json!(part.text);
        } else {
            return Err(bad("unknown Telegram send step"));
        }
        for file in &files {
            if let Some((width, height)) = file.dimensions {
                if width > height.max(1) * 20
                    || height > width.max(1) * 20
                    || file.bytes.len() > 8 * 1024 * 1024
                {
                    return Err(bad("预览图超出Telegram限制"));
                }
            }
        }
        Ok(PreparedDelivery { parameters, files })
    }
    fn send<'a>(
        &'a self,
        credentials: &'a str,
        part: &'a Part,
        prepared: PreparedDelivery,
    ) -> DeliveryFuture<'a> {
        Box::pin(async move {
            let files: Vec<_> = prepared
                .files
                .into_iter()
                .enumerate()
                .map(|(i, file)| Upload {
                    field: if part.method == "sendMediaGroup" {
                        format!("media{i}")
                    } else if part.method == "sendDocument" {
                        "document".into()
                    } else {
                        "photo".into()
                    },
                    filename: file.filename,
                    mime: file.mime,
                    bytes: file.bytes,
                })
                .collect();
            let value = self
                .api
                .request(
                    credentials,
                    &part.method,
                    prepared.parameters,
                    (!files.is_empty()).then_some(files),
                )
                .await?;
            let messages: Option<Vec<String>> = if part.method == "sendMediaGroup" {
                value
                    .as_array()
                    .filter(|items| items.len() == part.media.len())
                    .and_then(|items| {
                        items
                            .iter()
                            .map(|item| id_string(item.get("message_id")))
                            .collect()
                    })
            } else {
                id_string(value.get("message_id")).map(|id| vec![id])
            };
            messages.filter(|ids| !ids.is_empty()).ok_or(DeliveryError {
                code: "response_lost",
                retry_after: None,
                unknown: true,
            })
        })
    }
    fn cooldown_ms(&self) -> (i64, i64) {
        (100, 3000)
    }
}
