use crate::common::permission::AllowedAction;
use crate::common::response::{KError, Success};
use crate::common::{check_password, hash_password};
use crate::handlers::session::AuthedUser;
use crate::service::user_service::{MenuItem, UserRole, UserService};
use actix_web::{HttpResponse, Responder, web};
use serde::{Deserialize, Serialize};
use std::convert::TryFrom;

#[derive(Deserialize)]
pub struct RegisterRequest {
    pub username: String,
    pub password: String,
}

pub async fn register_user(
    form: web::Json<RegisterRequest>,
    user_service: web::Data<UserService>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    // only admin can register user
    if current.0.role != UserRole::ADMIN {
        return Err(KError::Forbidden);
    }

    let username = form.username.trim();
    if username.is_empty() {
        return Err(KError::BadRequest("Username is required".into()));
    }
    if form.password.is_empty() {
        return Err(KError::BadRequest("Password is required".into()));
    }

    match user_service.insert_user(&username.to_string(), &hash_password(&form.password)) {
        Ok(_) => Ok(HttpResponse::Ok().finish()),
        Err(e) => Err(KError::BadRequest(e.to_string())),
    }
}

#[derive(Deserialize)]
pub struct UpdatePasswordRequest {
    pub username: Option<String>,
    pub old_password: Option<String>,
    pub new_password: String,
}

pub async fn update_password(
    form: web::Json<UpdatePasswordRequest>,
    user_service: web::Data<UserService>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if form.new_password.is_empty() {
        return Err(KError::BadRequest("New password is required".into()));
    }

    let target_username = form
        .username
        .as_ref()
        .unwrap_or(&current.0.username)
        .as_str();

    if current.0.role != UserRole::ADMIN && target_username != current.0.username.as_str() {
        return Err(KError::Forbidden);
    }

    let user = user_service
        .get_by_name(&target_username.to_string())
        .map_err(|_| KError::BadRequest("User not found".into()))?;

    if current.0.role != UserRole::ADMIN {
        let old_password = form
            .old_password
            .as_ref()
            .ok_or_else(|| KError::BadRequest("Old password is required".into()))?;
        if !check_password(old_password, &user.password) {
            return Err(KError::BadRequest("Invalid password".into()));
        }
    }

    user_service.update_password_by_name(&user.username, &hash_password(&form.new_password))?;
    Ok(HttpResponse::Ok().finish())
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateUsernameRequest {
    pub username: String,
    pub new_username: String,
}

#[derive(Serialize)]
pub struct UpdateUsernameResponse {
    pub username: String,
}

pub async fn update_username(
    form: web::Json<UpdateUsernameRequest>,
    user_service: web::Data<UserService>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role != UserRole::ADMIN {
        return Err(KError::Forbidden);
    }
    let username = user_service.update_username(&form.username, &form.new_username)?;
    Success::json(UpdateUsernameResponse { username })
}

#[derive(Deserialize)]
pub struct UpdateRoleRequest {
    pub username: String,
    pub role: i32,
}

pub async fn update_role(
    form: web::Json<UpdateRoleRequest>,
    user_service: web::Data<UserService>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role != UserRole::ADMIN {
        return Err(KError::Forbidden);
    }

    let role =
        UserRole::try_from(form.role).map_err(|_| KError::BadRequest("Invalid role".into()))?;
    user_service.update_role_by_name(&form.username, role)?;
    Ok(HttpResponse::Ok().finish())
}

#[derive(Deserialize)]
pub struct LoginRequest {
    pub username: String,
    pub password: String,
}

#[derive(Serialize)]
pub struct LoginResponse {
    pub username: String,
    pub role: UserRole,
    pub menu: Vec<MenuItem>,
    pub allowed_actions: Vec<AllowedAction>,
}

fn build_allowed_actions(role: UserRole) -> Vec<AllowedAction> {
    let mut allowed_actions = Vec::new();
    if matches!(role, UserRole::ADMIN | UserRole::MANAGER) {
        allowed_actions.push(AllowedAction::UploadImage);
        allowed_actions.push(AllowedAction::ManageSimilarity);
    }
    if matches!(role, UserRole::ADMIN) {
        allowed_actions.push(AllowedAction::RegisterUser);
        allowed_actions.push(AllowedAction::UpdateUserRole);
        allowed_actions.push(AllowedAction::UpdateUsername);
        allowed_actions.push(AllowedAction::ManageChannels);
    }
    if matches!(role, UserRole::USER | UserRole::MANAGER | UserRole::ADMIN) {
        allowed_actions.push(AllowedAction::AddTag);
        allowed_actions.push(AllowedAction::BatchAddTag);
    }
    allowed_actions
}

pub async fn login_user(
    form: web::Json<LoginRequest>,
    user_service: web::Data<UserService>,
) -> Result<impl Responder, KError> {
    let user = user_service
        .get_by_name(&form.username)
        .map_err(|_| KError::BadRequest("Invalid username".into()))?;

    if check_password(&form.password, &user.password) {
        let session_id = user_service.create_session(user.id)?;
        Success::json_with_cookie(
            LoginResponse {
                username: user.username,
                role: user.role,
                menu: user.role.menu_entries(),
                allowed_actions: build_allowed_actions(user.role),
            },
            "session-id",
            session_id,
        )
    } else {
        Err(KError::BadRequest("Invalid password".into()))
    }
}

pub async fn check_user(current: AuthedUser) -> Result<impl Responder, KError> {
    Success::json(LoginResponse {
        username: current.0.username.clone(),
        role: current.0.role,
        menu: current.0.role.menu_entries(),
        allowed_actions: build_allowed_actions(current.0.role),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::session::Session;
    use crate::test_support::TestDatabase;
    use actix_web::{App, http::StatusCode, test as actix_test};
    use serde_json::{Value, json};
    use std::sync::Arc;

    fn authed(id: i32, username: &str, role: UserRole) -> AuthedUser {
        AuthedUser(Arc::new(Session {
            id,
            username: username.into(),
            role,
        }))
    }

    #[test]
    fn allowed_actions_follow_role_boundaries() {
        let visitor = build_allowed_actions(UserRole::VISITOR);
        assert!(visitor.is_empty());

        let user = build_allowed_actions(UserRole::USER);
        assert_eq!(
            user,
            vec![AllowedAction::AddTag, AllowedAction::BatchAddTag]
        );

        let manager = build_allowed_actions(UserRole::MANAGER);
        assert_eq!(
            manager,
            vec![
                AllowedAction::UploadImage,
                AllowedAction::ManageSimilarity,
                AllowedAction::AddTag,
                AllowedAction::BatchAddTag,
            ]
        );

        let admin = build_allowed_actions(UserRole::ADMIN);
        assert!(admin.contains(&AllowedAction::UploadImage));
        assert!(admin.contains(&AllowedAction::RegisterUser));
        assert!(admin.contains(&AllowedAction::UpdateUserRole));
        assert!(admin.contains(&AllowedAction::UpdateUsername));
        assert!(admin.contains(&AllowedAction::AddTag));
        assert!(admin.contains(&AllowedAction::BatchAddTag));
    }

    #[actix_web::test]
    async fn login_cookie_authenticates_the_user_check_route() {
        let database = TestDatabase::new();
        let app = actix_test::init_service(
            App::new()
                .app_data(web::Data::new(UserService::new(database.pool.clone())))
                .route("/login", web::post().to(login_user))
                .route("/check", web::get().to(check_user)),
        )
        .await;

        let invalid = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/login")
                .set_json(json!({"username": "admin", "password": "wrong"}))
                .to_request(),
        )
        .await;
        assert_eq!(invalid.status(), StatusCode::BAD_REQUEST);

        let login = actix_test::call_service(
            &app,
            actix_test::TestRequest::post()
                .uri("/login")
                .set_json(json!({
                    "username": "admin",
                    "password": crate::test_support::TEST_ADMIN_PASSWORD,
                }))
                .to_request(),
        )
        .await;
        assert_eq!(login.status(), StatusCode::OK);
        let cookie = login
            .response()
            .cookies()
            .find(|cookie| cookie.name() == "session-id")
            .expect("login must set a session cookie")
            .into_owned();
        let login_body: Value = actix_test::read_body_json(login).await;
        assert_eq!(login_body["username"], "admin");
        assert_eq!(login_body["role"], "ADMIN");
        assert!(
            login_body["allowed_actions"]
                .as_array()
                .unwrap()
                .contains(&Value::String("update_username".into()))
        );

        let check = actix_test::call_service(
            &app,
            actix_test::TestRequest::get()
                .uri("/check")
                .cookie(cookie)
                .to_request(),
        )
        .await;
        assert_eq!(check.status(), StatusCode::OK);
        let check_body: Value = actix_test::read_body_json(check).await;
        assert_eq!(check_body["username"], "admin");
        assert!(
            check_body["allowed_actions"]
                .as_array()
                .unwrap()
                .contains(&Value::String("update_username".into()))
        );
        assert!(
            check_body["allowed_actions"]
                .as_array()
                .unwrap()
                .contains(&Value::String("register_user".into()))
        );
    }

    #[actix_web::test]
    async fn only_admin_can_rename_self_or_other_users() {
        let database = TestDatabase::new();
        let service = web::Data::new(UserService::new(database.pool.clone()));
        service
            .insert_user(&"other".into(), &"hash".into())
            .unwrap();
        for role in [UserRole::VISITOR, UserRole::USER, UserRole::MANAGER] {
            for target in ["admin", "other"] {
                assert!(matches!(
                    update_username(
                        web::Json(UpdateUsernameRequest {
                            username: target.into(),
                            new_username: "forbidden".into()
                        }),
                        service.clone(),
                        authed(2, "other", role)
                    )
                    .await,
                    Err(KError::Forbidden)
                ));
            }
        }
        assert!(
            update_username(
                web::Json(UpdateUsernameRequest {
                    username: "admin".into(),
                    new_username: "owner".into()
                }),
                service.clone(),
                authed(1, "admin", UserRole::ADMIN)
            )
            .await
            .is_ok()
        );
        assert!(
            update_username(
                web::Json(UpdateUsernameRequest {
                    username: "other".into(),
                    new_username: "renamed".into()
                }),
                service.clone(),
                authed(1, "owner", UserRole::ADMIN)
            )
            .await
            .is_ok()
        );
        assert_eq!(service.get_by_name(&"owner".into()).unwrap().id, 1);
        assert!(service.get_by_name(&"renamed".into()).is_ok());
    }

    #[actix_web::test]
    async fn registration_is_admin_only_and_hashes_the_password() {
        let database = TestDatabase::new();
        let service = web::Data::new(UserService::new(database.pool.clone()));
        let request = || {
            web::Json(RegisterRequest {
                username: "new-user".into(),
                password: "secret".into(),
            })
        };

        let denied = register_user(
            request(),
            service.clone(),
            authed(2, "manager", UserRole::MANAGER),
        )
        .await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        register_user(
            request(),
            service.clone(),
            authed(1, "admin", UserRole::ADMIN),
        )
        .await
        .unwrap();
        let created = service.get_by_name(&"new-user".into()).unwrap();
        assert!(created.role == UserRole::USER);
        assert_ne!(created.password, "secret");
        assert!(check_password("secret", &created.password));

        let duplicate =
            register_user(request(), service, authed(1, "admin", UserRole::ADMIN)).await;
        assert!(matches!(duplicate, Err(KError::BadRequest(_))));
    }

    #[actix_web::test]
    async fn users_need_the_old_password_for_self_service_password_changes() {
        let database = TestDatabase::new();
        let service = web::Data::new(UserService::new(database.pool.clone()));
        service
            .insert_user(&"alice".into(), &hash_password("old-secret"))
            .unwrap();
        let alice = service.get_by_name(&"alice".into()).unwrap();

        let missing_old = update_password(
            web::Json(UpdatePasswordRequest {
                username: None,
                old_password: None,
                new_password: "new-secret".into(),
            }),
            service.clone(),
            authed(alice.id, "alice", UserRole::USER),
        )
        .await;
        assert!(matches!(missing_old, Err(KError::BadRequest(_))));

        let wrong_old = update_password(
            web::Json(UpdatePasswordRequest {
                username: Some("alice".into()),
                old_password: Some("wrong".into()),
                new_password: "new-secret".into(),
            }),
            service.clone(),
            authed(alice.id, "alice", UserRole::USER),
        )
        .await;
        assert!(matches!(wrong_old, Err(KError::BadRequest(_))));

        update_password(
            web::Json(UpdatePasswordRequest {
                username: None,
                old_password: Some("old-secret".into()),
                new_password: "new-secret".into(),
            }),
            service.clone(),
            authed(alice.id, "alice", UserRole::USER),
        )
        .await
        .unwrap();
        assert!(check_password(
            "new-secret",
            &service.get_by_name(&"alice".into()).unwrap().password
        ));

        let cross_user = update_password(
            web::Json(UpdatePasswordRequest {
                username: Some("admin".into()),
                old_password: Some("new-secret".into()),
                new_password: "forbidden".into(),
            }),
            service,
            authed(alice.id, "alice", UserRole::USER),
        )
        .await;
        assert!(matches!(cross_user, Err(KError::Forbidden)));
    }

    #[actix_web::test]
    async fn only_admins_can_reset_passwords_and_change_valid_roles() {
        let database = TestDatabase::new();
        let service = web::Data::new(UserService::new(database.pool.clone()));
        service
            .insert_user(&"bob".into(), &hash_password("initial"))
            .unwrap();

        let denied = update_role(
            web::Json(UpdateRoleRequest {
                username: "bob".into(),
                role: UserRole::MANAGER as i32,
            }),
            service.clone(),
            authed(2, "manager", UserRole::MANAGER),
        )
        .await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        let invalid = update_role(
            web::Json(UpdateRoleRequest {
                username: "bob".into(),
                role: 99,
            }),
            service.clone(),
            authed(1, "admin", UserRole::ADMIN),
        )
        .await;
        assert!(matches!(invalid, Err(KError::BadRequest(_))));

        update_role(
            web::Json(UpdateRoleRequest {
                username: "bob".into(),
                role: UserRole::MANAGER as i32,
            }),
            service.clone(),
            authed(1, "admin", UserRole::ADMIN),
        )
        .await
        .unwrap();
        assert!(service.get_by_name(&"bob".into()).unwrap().role == UserRole::MANAGER);

        update_password(
            web::Json(UpdatePasswordRequest {
                username: Some("bob".into()),
                old_password: None,
                new_password: "admin-reset".into(),
            }),
            service.clone(),
            authed(1, "admin", UserRole::ADMIN),
        )
        .await
        .unwrap();
        assert!(check_password(
            "admin-reset",
            &service.get_by_name(&"bob".into()).unwrap().password
        ));
    }

    #[actix_web::test]
    async fn user_mutations_reject_empty_credentials_and_trim_usernames() {
        let database = TestDatabase::new();
        let service = web::Data::new(UserService::new(database.pool.clone()));
        let admin = || authed(1, "admin", UserRole::ADMIN);

        let blank_username = register_user(
            web::Json(RegisterRequest {
                username: "   ".into(),
                password: "secret".into(),
            }),
            service.clone(),
            admin(),
        )
        .await;
        assert!(matches!(blank_username, Err(KError::BadRequest(_))));

        let blank_password = register_user(
            web::Json(RegisterRequest {
                username: "empty-password".into(),
                password: String::new(),
            }),
            service.clone(),
            admin(),
        )
        .await;
        assert!(matches!(blank_password, Err(KError::BadRequest(_))));

        register_user(
            web::Json(RegisterRequest {
                username: "  trimmed-user  ".into(),
                password: "secret".into(),
            }),
            service.clone(),
            admin(),
        )
        .await
        .unwrap();
        assert!(service.get_by_name(&"trimmed-user".into()).is_ok());
        assert!(service.get_by_name(&"  trimmed-user  ".into()).is_err());

        let empty_new_password = update_password(
            web::Json(UpdatePasswordRequest {
                username: Some("trimmed-user".into()),
                old_password: None,
                new_password: String::new(),
            }),
            service.clone(),
            admin(),
        )
        .await;
        assert!(matches!(empty_new_password, Err(KError::BadRequest(_))));
        assert!(check_password(
            "secret",
            &service
                .get_by_name(&"trimmed-user".into())
                .unwrap()
                .password
        ));
    }
}
