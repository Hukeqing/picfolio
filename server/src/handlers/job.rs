use crate::common::response::{KError, Success};
use crate::handlers::session::AuthedUser;
use crate::service::job_service::{JobCategory, JobService};
use crate::service::user_service::UserRole;
use actix_web::{HttpResponse, Responder, web};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct JobQuery {
    pub status: Option<String>,
    pub kind: Option<String>,
    pub category: Option<JobCategory>,
    pub page: Option<u32>,
    pub page_size: Option<u32>,
}

pub async fn list_jobs(
    jobs: web::Data<JobService>,
    query: web::Query<JobQuery>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(jobs.list_page(
        query.status.as_deref(),
        query.kind.as_deref(),
        query.category,
        query.page.unwrap_or(1),
        query.page_size.unwrap_or(20),
    )?)
}

pub async fn get_job(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    jobs.get(&id)?
        .map(Success::json)
        .ok_or_else(|| KError::NotFound("Job not found".into()))
}

pub async fn update_job_execution_config(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    input: web::Json<serde_json::Value>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(jobs.set_execution_config(&id, input.into_inner())?)
}

pub async fn cancel_job(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(jobs.request_cancel(&id)?)
}

pub async fn retry_job(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(jobs.retry_failed(&id)?)
}

pub async fn run_job_now(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(jobs.run_now(&id)?)
}

pub async fn pause_job(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(jobs.set_paused(&id, true)?)
}

pub async fn resume_job(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    Success::json(jobs.set_paused(&id, false)?)
}

pub async fn delete_job(
    jobs: web::Data<JobService>,
    id: web::Path<String>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    require_admin(&current)?;
    jobs.delete(&id)?;
    Ok(HttpResponse::NoContent().finish())
}

fn require_admin(current: &AuthedUser) -> Result<(), KError> {
    if current.0.role < UserRole::ADMIN {
        return Err(KError::Forbidden);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::session::SessionCache;
    use crate::service::user_service::{User, UserRole};
    use crate::test_support::TestDatabase;
    use actix_web::cookie::Cookie;
    use actix_web::{App, http::StatusCode, test};
    use serde_json::{Value, json};
    use std::sync::RwLock;

    #[actix_web::test]
    async fn pause_and_resume_routes_are_admin_only_and_return_persistent_state() {
        let database = TestDatabase::new();
        let jobs = JobService::new(database.pool.clone());
        let id = jobs.create("crawler", "periodic", json!({}), None).unwrap();
        let mut sessions = SessionCache::new();
        let admin = sessions.add(User {
            id: 1,
            username: "admin".into(),
            password: "hash".into(),
            role: UserRole::ADMIN,
        });
        let user = sessions.add(User {
            id: 2,
            username: "user".into(),
            password: "hash".into(),
            role: UserRole::USER,
        });
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(jobs))
                .app_data(web::Data::new(RwLock::new(sessions)))
                .route("/jobs/{id}/pause", web::post().to(pause_job))
                .route("/jobs/{id}/resume", web::post().to(resume_job)),
        )
        .await;
        for action in ["pause", "resume"] {
            let url = format!("/jobs/{id}/{action}");
            let denied = test::call_service(
                &app,
                test::TestRequest::post()
                    .uri(&url)
                    .cookie(Cookie::new("session-id", user.clone()))
                    .to_request(),
            )
            .await;
            assert_eq!(denied.status(), StatusCode::FORBIDDEN);
            let response = test::call_service(
                &app,
                test::TestRequest::post()
                    .uri(&url)
                    .cookie(Cookie::new("session-id", admin.clone()))
                    .to_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let body: Value = test::read_body_json(response).await;
            assert_eq!(body["paused"], action == "pause");
            assert_eq!(body["status"], "queued");
        }
    }

    #[actix_web::test]
    async fn job_routes_enforce_admin_and_support_the_terminal_lifecycle() {
        let database = TestDatabase::new();
        let jobs = JobService::new(database.pool.clone());
        let job_id = jobs
            .create("test", "manual", json!({"creator": 1}), Some(1))
            .unwrap();
        let mut sessions = SessionCache::new();
        let admin_session = sessions.add(User {
            id: 1,
            username: "admin".into(),
            password: "hash".into(),
            role: UserRole::ADMIN,
        });
        let user_session = sessions.add(User {
            id: 2,
            username: "user".into(),
            password: "hash".into(),
            role: UserRole::USER,
        });
        let app = test::init_service(
            App::new()
                .app_data(web::Data::new(jobs))
                .app_data(web::Data::new(RwLock::new(sessions)))
                .service(
                    web::scope("/jobs")
                        .route("", web::get().to(list_jobs))
                        .route("/{id}", web::get().to(get_job))
                        .route("/{id}/cancel", web::post().to(cancel_job))
                        .route("/{id}/retry", web::post().to(retry_job))
                        .route("/{id}", web::delete().to(delete_job)),
                ),
        )
        .await;

        let anonymous =
            test::call_service(&app, test::TestRequest::get().uri("/jobs").to_request()).await;
        assert_eq!(anonymous.status(), StatusCode::UNAUTHORIZED);

        let forbidden = test::call_service(
            &app,
            test::TestRequest::get()
                .uri("/jobs")
                .cookie(Cookie::new("session-id", user_session))
                .to_request(),
        )
        .await;
        assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

        let list = test::call_service(
            &app,
            test::TestRequest::get()
                .uri("/jobs?page=1&page_size=500")
                .cookie(Cookie::new("session-id", admin_session.clone()))
                .to_request(),
        )
        .await;
        assert_eq!(list.status(), StatusCode::OK);
        let body: Value = test::read_body_json(list).await;
        assert_eq!(body["page_size"], 100);
        assert_eq!(body["total"], 1);
        assert_eq!(body["items"][0]["id"], job_id);
        assert_eq!(body["items"][0]["category"], "one_off");
        assert!(body["items"][0]["params"].get("creator").is_none());

        for (category, total) in [("background", 0), ("one_off", 1)] {
            let response = test::call_service(
                &app,
                test::TestRequest::get()
                    .uri(&format!("/jobs?category={category}"))
                    .cookie(Cookie::new("session-id", admin_session.clone()))
                    .to_request(),
            )
            .await;
            assert_eq!(response.status(), StatusCode::OK);
            let body: Value = test::read_body_json(response).await;
            assert_eq!(body["total"], total);
        }
        let invalid_category = test::call_service(
            &app,
            test::TestRequest::get()
                .uri("/jobs?category=unknown")
                .cookie(Cookie::new("session-id", admin_session.clone()))
                .to_request(),
        )
        .await;
        assert_eq!(invalid_category.status(), StatusCode::BAD_REQUEST);

        let cancel = test::call_service(
            &app,
            test::TestRequest::post()
                .uri(&format!("/jobs/{job_id}/cancel"))
                .cookie(Cookie::new("session-id", admin_session.clone()))
                .to_request(),
        )
        .await;
        assert_eq!(cancel.status(), StatusCode::OK);
        let body: Value = test::read_body_json(cancel).await;
        assert_eq!(body["status"], "cancelled");

        let delete = test::call_service(
            &app,
            test::TestRequest::delete()
                .uri(&format!("/jobs/{job_id}"))
                .cookie(Cookie::new("session-id", admin_session.clone()))
                .to_request(),
        )
        .await;
        assert_eq!(delete.status(), StatusCode::NO_CONTENT);

        let missing = test::call_service(
            &app,
            test::TestRequest::get()
                .uri(&format!("/jobs/{job_id}"))
                .cookie(Cookie::new("session-id", admin_session))
                .to_request(),
        )
        .await;
        assert_eq!(missing.status(), StatusCode::NOT_FOUND);
    }
}
