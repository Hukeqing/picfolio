use serde_json::Value;
use std::{future::Future, pin::Pin, time::Duration};
pub type ApiFuture<'a> = Pin<Box<dyn Future<Output = Result<Value, ApiError>> + Send + 'a>>;
pub use super::delivery::DeliveryError as ApiError;
pub struct Upload {
    pub field: String,
    pub filename: String,
    pub mime: &'static str,
    pub bytes: Vec<u8>,
}
pub trait Telegram: Send + Sync {
    fn request<'a>(
        &'a self,
        token: &'a str,
        method: &'a str,
        params: Value,
        upload: Option<Vec<Upload>>,
    ) -> ApiFuture<'a>;
}
pub struct HttpTelegram {
    client: reqwest::Client,
}

// Telegram descriptions are untrusted input. Keep diagnostics to a single,
// bounded line and remove credentials and URLs before sending them to logs.
fn safe_description(value: Option<&str>, token: &str) -> String {
    let Some(value) = value else {
        return "(missing)".into();
    };
    let value = if token.is_empty() {
        value.to_owned()
    } else {
        value.replace(token, "[redacted]")
    };
    let mut result = String::new();
    for word in value.split_whitespace() {
        if !result.is_empty() {
            result.push(' ');
        }
        let lower = word.to_ascii_lowercase();
        if lower.contains("http:")
            || lower.contains("https:")
            || lower.contains("api.telegram.org")
            || lower.contains("%3a")
            || lower.contains("%2f")
            || lower.contains("bot%")
            || (word.contains(':') && word.chars().any(|c| c.is_ascii_digit()) && word.len() > 16)
        {
            result.push_str("[redacted]");
        } else {
            result.extend(word.chars().filter(|c| !c.is_control()).take(128));
        }
        if result.chars().count() >= 256 {
            break;
        }
    }
    result.chars().take(256).collect()
}

fn report_check_error(message: &str) {
    // Production's existing file filter only forwards INFO; stderr also makes
    // these diagnostics available through container logs.
    log::info!("{message}");
    eprintln!("{message}");
}

fn log_receiver_method(method: &str) -> bool {
    matches!(method, "getWebhookInfo" | "getUpdates")
}
impl HttpTelegram {
    pub fn new() -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .connect_timeout(Duration::from_secs(8))
                .build()?,
        })
    }
}
impl Telegram for HttpTelegram {
    fn request<'a>(
        &'a self,
        token: &'a str,
        method: &'a str,
        params: Value,
        upload: Option<Vec<Upload>>,
    ) -> ApiFuture<'a> {
        Box::pin(async move {
            let send = method.starts_with("send");
            let limit = if method == "getUpdates" {
                35
            } else if upload.is_some() {
                30
            } else {
                10
            };
            let url = format!("https://api.telegram.org/bot{token}/{method}");
            let mut request = self.client.post(url).timeout(Duration::from_secs(limit));
            if let Some(upload) = upload {
                let boundary = format!("picfolio{}", uuid::Uuid::new_v4().simple());
                let mut body = Vec::new();
                for (key, value) in params
                    .as_object()
                    .ok_or_else(|| ApiError::local("invalid_request"))?
                {
                    let value = if let Some(s) = value.as_str() {
                        s.to_owned()
                    } else {
                        value.to_string()
                    };
                    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{key}\"\r\n\r\n{value}\r\n").as_bytes());
                }
                for upload in upload {
                    body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"{}\"; filename=\"{}\"\r\nContent-Type: {}\r\n\r\n",upload.field,upload.filename,upload.mime).as_bytes());
                    body.extend_from_slice(&upload.bytes);
                    body.extend_from_slice(b"\r\n");
                }
                body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
                request = request
                    .header(
                        "Content-Type",
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(body);
            } else {
                request = request.header("Content-Type", "application/json").body(
                    serde_json::to_vec(&params).map_err(|_| ApiError::local("invalid_request"))?,
                );
            }
            let mut response = request.send().await.map_err(|e| {
                if log_receiver_method(method) {
                    report_check_error(&format!(
                        "telegram_api method={} error=request_failed timeout={} connect={}",
                        method,
                        e.is_timeout(),
                        e.is_connect()
                    ));
                }
                ApiError {
                    code: if e.is_connect() {
                        "connection_failed"
                    } else {
                        "network_error"
                    },
                    retry_after: None,
                    unknown: send && !e.is_connect(),
                }
            })?;
            let http_status = response.status().as_u16();
            let mut bytes = Vec::new();
            while let Some(chunk) = response.chunk().await.map_err(|e| {
                if log_receiver_method(method) {
                    report_check_error(&format!(
                        "telegram_api method={} http_status={} error=response_lost timeout={}",
                        method,
                        http_status,
                        e.is_timeout()
                    ));
                }
                ApiError {
                    code: "response_lost",
                    retry_after: None,
                    unknown: send,
                }
            })? {
                if bytes.len() + chunk.len() > 2 * 1024 * 1024 {
                    if log_receiver_method(method) {
                        report_check_error(&format!(
                            "telegram_api method={} http_status={} error=response_too_large",
                            method, http_status
                        ));
                    }
                    return Err(ApiError {
                        code: "response_too_large",
                        retry_after: None,
                        unknown: send,
                    });
                }
                bytes.extend_from_slice(&chunk);
            }
            let value: Value = serde_json::from_slice(&bytes).map_err(|_| {
                if log_receiver_method(method) {
                    report_check_error(&format!(
                        "telegram_api method={} http_status={} error=invalid_response",
                        method, http_status
                    ));
                }
                ApiError {
                    code: "invalid_response",
                    retry_after: None,
                    unknown: send,
                }
            })?;
            if value.get("ok").and_then(Value::as_bool) != Some(true) {
                let upstream_code = value.get("error_code").and_then(Value::as_i64);
                let code = upstream_code.unwrap_or(500);
                if log_receiver_method(method) {
                    let description =
                        safe_description(value.get("description").and_then(Value::as_str), token);
                    report_check_error(&format!(
                        "telegram_api method={} http_status={} telegram_error_code={:?} description={:?}",
                        method, http_status, upstream_code, description
                    ));
                }
                return Err(ApiError {
                    code: match code {
                        401 => "auth_error",
                        403 => "forbidden",
                        409 => "receiver_conflict",
                        429 => "rate_limited",
                        400 => "invalid_target_or_message",
                        _ => "upstream_error",
                    },
                    retry_after: if code == 429 {
                        Some(
                            value
                                .pointer("/parameters/retry_after")
                                .and_then(Value::as_i64)
                                .unwrap_or(30)
                                .max(1),
                        )
                    } else {
                        None
                    },
                    unknown: send && code >= 500,
                });
            }
            value.get("result").cloned().ok_or_else(|| {
                if log_receiver_method(method) {
                    report_check_error(&format!(
                        "telegram_api method={} http_status={} error=missing_result",
                        method, http_status
                    ));
                }
                ApiError {
                    code: "invalid_response",
                    retry_after: None,
                    unknown: send,
                }
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{log_receiver_method, safe_description};

    #[test]
    fn diagnostics_redact_tokens_urls_and_control_characters() {
        let token = "123456:secret_test_token";
        let message = format!(
            "Bad Gateway {token}\nhttps://api.telegram.org/bot{token}/getWebhookInfo\r\nnext"
        );
        let safe = safe_description(Some(&message), token);
        assert!(!safe.contains(token));
        assert!(!safe.contains("api.telegram.org"));
        assert!(!safe.contains('\n'));
        assert!(safe.contains("Bad Gateway"));
        assert_eq!(safe_description(None, token), "(missing)");
        assert!(safe_description(Some(&"x".repeat(1000)), token).len() <= 256);
    }

    #[test]
    fn receiver_diagnostics_cover_checks_and_polling_only() {
        assert!(log_receiver_method("getWebhookInfo"));
        assert!(log_receiver_method("getUpdates"));
        assert!(!log_receiver_method("sendMessage"));
    }
}
