use actix_web::body::BoxBody;
use actix_web::cookie::Cookie;
use actix_web::cookie::time::Duration;
use actix_web::{HttpResponse, ResponseError};
use serde::Serialize;
use std::sync::TryLockError;
use thiserror::Error;

pub struct Success {}

impl Success {
    pub fn empty() -> Result<HttpResponse, KError> {
        Ok(HttpResponse::Ok().finish())
    }

    pub fn json<V: Serialize>(data: V) -> Result<HttpResponse, KError> {
        Ok(HttpResponse::Ok().json(data))
    }

    pub fn json_with_cookie<V: Serialize>(
        data: V,
        key: &str,
        value: String,
    ) -> Result<HttpResponse, KError> {
        Ok(HttpResponse::Ok()
            .cookie(
                Cookie::build(key, value)
                    .path("/")
                    .max_age(Duration::days(7))
                    .finish(),
            )
            .json(data))
    }
}

#[derive(Serialize, Debug, Error)]
pub enum KError {
    #[error("Unauthorized")]
    Unauthorized,

    #[error("Bad request for {0}")]
    BadRequest(String),

    #[error("Not found: {0}")]
    NotFound(String),

    #[error("Conflict: {0}")]
    Conflict(String),

    #[error("Forbidden")]
    Forbidden,

    #[error("Internal server error")]
    InternalServerError(String),

    #[error("Too Many Requests")]
    TooManyRequests,

    #[error("Bad Gateway")]
    BadGateway(String),
}

impl ResponseError for KError {
    fn error_response(&self) -> HttpResponse<BoxBody> {
        match self {
            KError::Unauthorized => HttpResponse::Unauthorized().finish(),
            KError::BadRequest(msg) => HttpResponse::BadRequest().body(msg.clone()),
            KError::NotFound(msg) => HttpResponse::NotFound().body(msg.clone()),
            KError::Conflict(msg) => HttpResponse::Conflict().body(msg.clone()),
            KError::Forbidden => HttpResponse::Forbidden().finish(),
            KError::InternalServerError(msg) => {
                HttpResponse::InternalServerError().body(msg.clone())
            }
            KError::TooManyRequests => HttpResponse::TooManyRequests().finish(),
            KError::BadGateway(msg) => HttpResponse::BadGateway().body(msg.clone()),
        }
    }
}

impl From<String> for KError {
    fn from(msg: String) -> Self {
        KError::InternalServerError(msg)
    }
}

impl<T> From<TryLockError<T>> for KError {
    fn from(_value: TryLockError<T>) -> Self {
        KError::TooManyRequests
    }
}

impl From<std::io::Error> for KError {
    fn from(value: std::io::Error) -> Self {
        KError::BadGateway(value.to_string())
    }
}

impl From<serde_json::Error> for KError {
    fn from(value: serde_json::Error) -> Self {
        KError::BadRequest(value.to_string())
    }
}

/// 用于序列化 DateTime<Utc> 的模块
pub mod datetime_utc_serializer {
    use chrono::{DateTime, Utc};
    use serde::{self, Serializer};

    pub fn serialize<S>(dt: &DateTime<Utc>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(&dt.to_rfc3339())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use actix_web::http::StatusCode;
    use chrono::{DateTime, TimeZone, Utc};
    use serde_json::json;

    #[test]
    fn errors_map_to_their_expected_http_statuses() {
        let cases = [
            (KError::Unauthorized, StatusCode::UNAUTHORIZED),
            (KError::BadRequest("bad".into()), StatusCode::BAD_REQUEST),
            (KError::NotFound("missing".into()), StatusCode::NOT_FOUND),
            (KError::Conflict("conflict".into()), StatusCode::CONFLICT),
            (KError::Forbidden, StatusCode::FORBIDDEN),
            (
                KError::InternalServerError("broken".into()),
                StatusCode::INTERNAL_SERVER_ERROR,
            ),
            (KError::TooManyRequests, StatusCode::TOO_MANY_REQUESTS),
            (
                KError::BadGateway("upstream".into()),
                StatusCode::BAD_GATEWAY,
            ),
        ];

        for (error, expected) in cases {
            assert_eq!(error.error_response().status(), expected);
        }
    }

    #[test]
    fn io_errors_are_reported_as_bad_gateway() {
        let error = KError::from(std::io::Error::new(
            std::io::ErrorKind::NotFound,
            "missing file",
        ));
        assert_eq!(error.error_response().status(), StatusCode::BAD_GATEWAY);
    }

    #[actix_web::test]
    async fn success_helpers_build_empty_json_and_session_cookie_responses() {
        let empty = Success::empty().unwrap();
        assert_eq!(empty.status(), StatusCode::OK);
        assert!(
            actix_web::body::to_bytes(empty.into_body())
                .await
                .unwrap()
                .is_empty()
        );

        let json_response = Success::json(json!({"ok": true})).unwrap();
        assert_eq!(
            json_response.headers().get("content-type").unwrap(),
            "application/json"
        );
        assert_eq!(
            actix_web::body::to_bytes(json_response.into_body())
                .await
                .unwrap(),
            r#"{"ok":true}"#.as_bytes()
        );

        let cookie_response =
            Success::json_with_cookie(json!({"ok": true}), "session-id", "session".into()).unwrap();
        let cookie = cookie_response.cookies().next().unwrap();
        assert_eq!(cookie.name(), "session-id");
        assert_eq!(cookie.value(), "session");
        assert_eq!(cookie.path(), Some("/"));
        assert_eq!(cookie.max_age().unwrap().whole_days(), 7);
    }

    #[test]
    fn datetime_serializer_uses_rfc3339() {
        #[derive(Serialize)]
        struct Fixture {
            #[serde(with = "datetime_utc_serializer")]
            value: DateTime<Utc>,
        }

        let value = Utc.with_ymd_and_hms(2026, 2, 3, 4, 5, 6).unwrap();
        assert_eq!(
            serde_json::to_value(Fixture { value }).unwrap(),
            json!({"value": "2026-02-03T04:05:06+00:00"})
        );
    }
}

impl From<rusqlite::Error> for KError {
    fn from(error: rusqlite::Error) -> Self {
        Self::InternalServerError(format!("SQLite: {error}"))
    }
}
