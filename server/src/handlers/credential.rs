use crate::common::response::{KError, Success};
use crate::handlers::session::AuthedUser;
use crate::service::external_credential_service::{
    CreateCredential, ExternalCredentialService, UpdateCredential,
};
use crate::service::user_service::UserRole;
use actix_web::{Responder, web};
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialQuery {
    provider: Option<String>,
    page: Option<i64>,
    page_size: Option<i64>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CredentialVersion {
    expected_version: i64,
}

fn admin(current: &AuthedUser) -> Result<i32, KError> {
    if current.0.role < UserRole::ADMIN {
        return Err(KError::Forbidden);
    }
    Ok(current.0.id)
}

pub async fn providers(current: AuthedUser) -> Result<impl Responder, KError> {
    admin(&current)?;
    Success::json(crate::service::external_credential_service::providers())
}

pub async fn list(
    service: web::Data<ExternalCredentialService>,
    current: AuthedUser,
    query: web::Query<CredentialQuery>,
) -> Result<impl Responder, KError> {
    Success::json(service.list(
        admin(&current)?,
        query.provider.as_deref(),
        query.page.unwrap_or(1),
        query.page_size.unwrap_or(25),
    )?)
}

pub async fn get(
    service: web::Data<ExternalCredentialService>,
    current: AuthedUser,
    id: web::Path<String>,
) -> Result<impl Responder, KError> {
    Success::json(service.get(admin(&current)?, &id)?)
}

pub async fn create(
    service: web::Data<ExternalCredentialService>,
    current: AuthedUser,
    input: web::Json<CreateCredential>,
) -> Result<impl Responder, KError> {
    Success::json(service.create(admin(&current)?, input.into_inner())?)
}

pub async fn update(
    service: web::Data<ExternalCredentialService>,
    current: AuthedUser,
    id: web::Path<String>,
    input: web::Json<UpdateCredential>,
) -> Result<impl Responder, KError> {
    Success::json(service.update(admin(&current)?, &id, input.into_inner())?)
}

pub async fn set_default(
    service: web::Data<ExternalCredentialService>,
    current: AuthedUser,
    id: web::Path<String>,
    input: web::Json<CredentialVersion>,
) -> Result<impl Responder, KError> {
    Success::json(service.set_default(admin(&current)?, &id, input.expected_version)?)
}

pub async fn delete(
    service: web::Data<ExternalCredentialService>,
    current: AuthedUser,
    id: web::Path<String>,
    query: web::Query<CredentialVersion>,
) -> Result<impl Responder, KError> {
    service.delete(admin(&current)?, &id, query.expected_version)?;
    Success::empty()
}

pub async fn get_sync(
    service: web::Data<crate::service::crawler_service::CrawlerService>,
    current: AuthedUser,
    id: web::Path<String>,
) -> Result<impl Responder, KError> {
    Success::json(service.status(admin(&current)?, &id)?)
}
pub async fn update_sync(
    service: web::Data<crate::service::crawler_service::CrawlerService>,
    current: AuthedUser,
    id: web::Path<String>,
    input: web::Json<crate::service::crawler_service::SyncInput>,
) -> Result<impl Responder, KError> {
    Success::json(service.configure(admin(&current)?, &id, input.into_inner())?)
}
pub async fn run_sync(
    service: web::Data<crate::service::crawler_service::CrawlerService>,
    current: AuthedUser,
    id: web::Path<String>,
    input: web::Json<crate::service::crawler_service::SyncAction>,
) -> Result<impl Responder, KError> {
    Success::json(service.action(admin(&current)?, &id, input.into_inner(), false)?)
}
pub async fn reset_sync(
    service: web::Data<crate::service::crawler_service::CrawlerService>,
    current: AuthedUser,
    id: web::Path<String>,
    input: web::Json<crate::service::crawler_service::SyncAction>,
) -> Result<impl Responder, KError> {
    Success::json(service.action(admin(&current)?, &id, input.into_inner(), true)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::session::Session;
    use crate::test_support::TestDatabase;
    use actix_web::{App, HttpRequest, HttpResponse, test};
    use std::sync::Arc;

    fn authed(id: i32, role: UserRole) -> AuthedUser {
        AuthedUser(Arc::new(Session {
            id,
            username: "test-admin".into(),
            role,
        }))
    }

    // The production routes use the same handlers with AuthedUser extraction.
    #[actix_web::test]
    async fn owner_and_role_guards_cover_every_mutation_without_exposing_secrets() {
        let db = TestDatabase::new();
        let svc = web::Data::new(
            ExternalCredentialService::new(db.pool.clone(), "test-credential-key").unwrap(),
        );
        let request = || {
            web::Json(CreateCredential {
                provider: "pixiv".into(),
                display_name: "Account".into(),
                secret: "test-private-value".into(),
                make_default: false,
            })
        };
        for role in [UserRole::VISITOR, UserRole::USER, UserRole::MANAGER] {
            assert!(matches!(
                create(svc.clone(), authed(1, role), request()).await,
                Err(KError::Forbidden)
            ));
        }
        let created = create(svc.clone(), authed(1, UserRole::ADMIN), request())
            .await
            .unwrap();
        let response = created.respond_to(&test::TestRequest::default().to_http_request());
        let bytes = actix_web::body::to_bytes(response.into_body())
            .await
            .ok()
            .unwrap();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let id = json["id"].as_str().unwrap().to_owned();
        assert!(
            !String::from_utf8(bytes.to_vec())
                .unwrap()
                .contains("test-private-value")
        );
        assert!(json.get("encrypted_secret").is_none());
        assert!(matches!(
            get(
                svc.clone(),
                authed(2, UserRole::ADMIN),
                web::Path::from(id.clone())
            )
            .await,
            Err(KError::NotFound(_))
        ));
        assert!(matches!(
            update(
                svc.clone(),
                authed(2, UserRole::ADMIN),
                web::Path::from(id.clone()),
                web::Json(UpdateCredential {
                    expected_version: 0,
                    display_name: Some("other".into()),
                    secret: None,
                    remove_fields: vec![],
                })
            )
            .await,
            Err(KError::NotFound(_))
        ));
        assert!(matches!(
            set_default(
                svc.clone(),
                authed(2, UserRole::ADMIN),
                web::Path::from(id.clone()),
                web::Json(CredentialVersion {
                    expected_version: 0
                })
            )
            .await,
            Err(KError::NotFound(_))
        ));
        assert!(matches!(
            delete(
                svc.clone(),
                authed(2, UserRole::ADMIN),
                web::Path::from(id.clone()),
                web::Query(CredentialVersion {
                    expected_version: 0
                })
            )
            .await,
            Err(KError::NotFound(_))
        ));
        for role in [UserRole::VISITOR, UserRole::USER, UserRole::MANAGER] {
            assert!(matches!(
                get(svc.clone(), authed(1, role), web::Path::from(id.clone())).await,
                Err(KError::Forbidden)
            ));
            assert!(matches!(
                list(
                    svc.clone(),
                    authed(1, role),
                    web::Query(CredentialQuery {
                        provider: None,
                        page: None,
                        page_size: None
                    })
                )
                .await,
                Err(KError::Forbidden)
            ));
            assert!(matches!(
                update(
                    svc.clone(),
                    authed(1, role),
                    web::Path::from(id.clone()),
                    web::Json(UpdateCredential {
                        expected_version: 0,
                        display_name: None,
                        secret: Some("other".into()),
                        remove_fields: vec![],
                    })
                )
                .await,
                Err(KError::Forbidden)
            ));
            assert!(matches!(
                set_default(
                    svc.clone(),
                    authed(1, role),
                    web::Path::from(id.clone()),
                    web::Json(CredentialVersion {
                        expected_version: 0
                    })
                )
                .await,
                Err(KError::Forbidden)
            ));
            assert!(matches!(
                delete(
                    svc.clone(),
                    authed(1, role),
                    web::Path::from(id.clone()),
                    web::Query(CredentialVersion {
                        expected_version: 0
                    })
                )
                .await,
                Err(KError::Forbidden)
            ));
        }
    }

    #[actix_web::test]
    async fn json_inputs_reject_unknown_fields_without_serializing_credentials() {
        // Exercise Actix JSON decoding, independently of the production session extractor.
        async fn decode(_: web::Json<CreateCredential>, _: HttpRequest) -> HttpResponse {
            HttpResponse::Ok().finish()
        }
        let app = test::init_service(App::new().route("/", web::post().to(decode))).await;
        let response=test::call_service(&app,test::TestRequest::post().uri("/").set_json(serde_json::json!({"provider":"pixiv","display_name":"test","secret":"test-only","owner_user_id":2})).to_request()).await;
        assert_eq!(response.status(), 400);
    }
}
