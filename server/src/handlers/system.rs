use crate::common::response::{KError, Success};
use crate::db::DbPool;
use actix_web::{Responder, web};

pub async fn get_version(db_conn: web::Data<DbPool>) -> Result<impl Responder, KError> {
    let conn = db_conn
        .get()
        .map_err(|e| KError::InternalServerError(format!("DB pool error: {}", e)))?;

    let version: Option<String> = conn
        .query_row(
            "SELECT value FROM config WHERE key = 'version' LIMIT 1",
            [],
            |row| row.get(0),
        )
        .ok();

    let fallback = option_env!("PICFOLIO_BUILD_VERSION").unwrap_or(env!("CARGO_PKG_VERSION"));
    let value = version.unwrap_or_else(|| fallback.to_string());
    Ok(Success::json(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;
    use actix_web::{App, http::StatusCode, test as actix_test};
    use serde_json::Value;

    #[actix_web::test]
    async fn version_endpoint_returns_the_database_build_version() {
        let database = TestDatabase::new();
        let expected: String = database
            .pool
            .get()
            .unwrap()
            .query_row(
                "SELECT value FROM config WHERE key = 'version'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(database.pool.clone()))
                .route("/version", web::get().to(get_version)),
        )
        .await;

        let response = actix_test::call_service(
            &app,
            actix_test::TestRequest::get().uri("/version").to_request(),
        )
        .await;
        assert_eq!(response.status(), StatusCode::OK);
        let body: Value = actix_test::read_body_json(response).await;
        assert_eq!(body, expected);
    }
}
