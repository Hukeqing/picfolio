use crate::common::response::KError;
use crate::service::user_service::{User, UserRole, UserService};
use actix_web::dev::Payload;
use actix_web::web::Data;
use actix_web::{FromRequest, HttpRequest};
#[cfg(test)]
use std::collections::HashMap;
use std::future::{Ready, ready};
use std::sync::Arc;
#[cfg(test)]
use std::sync::RwLock;
#[cfg(test)]
use uuid::Uuid;

pub struct Session {
    pub id: i32,
    pub username: String,
    pub role: UserRole,
}

impl From<User> for Session {
    fn from(user: User) -> Self {
        Self {
            id: user.id,
            username: user.username,
            role: user.role,
        }
    }
}

pub struct AuthedUser(pub Arc<Session>);

impl FromRequest for AuthedUser {
    type Error = KError;
    type Future = Ready<Result<Self, Self::Error>>;

    fn from_request(req: &HttpRequest, _payload: &mut Payload) -> Self::Future {
        ready(deal_auth_cookie(req).map(AuthedUser))
    }
}

fn deal_auth_cookie(req: &HttpRequest) -> Result<Arc<Session>, KError> {
    let Some(token) = req.cookie("session-id") else {
        return Err(KError::Unauthorized);
    };
    if let Some(service) = req.app_data::<Data<UserService>>() {
        let user = service
            .get_by_session_token(token.value())?
            .ok_or(KError::Unauthorized)?;
        return Ok(Arc::new(Session::from(user)));
    }
    #[cfg(test)]
    if let Some(cache) = req.app_data::<Data<RwLock<SessionCache>>>() {
        return cache
            .read()
            .map_err(|error| KError::InternalServerError(error.to_string()))?
            .get(token.value())
            .ok_or(KError::Unauthorized);
    }
    Err(KError::InternalServerError(
        "UserService is not configured".into(),
    ))
}

#[cfg(test)]
pub struct SessionCache {
    cache: HashMap<String, Arc<Session>>,
}

#[cfg(test)]
impl SessionCache {
    pub fn new() -> Self {
        Self {
            cache: HashMap::new(),
        }
    }

    pub fn add(&mut self, user: User) -> String {
        let token = Uuid::new_v4().to_string();
        self.cache
            .insert(token.clone(), Arc::new(Session::from(user)));
        token
    }

    fn get(&self, token: &str) -> Option<Arc<Session>> {
        self.cache.get(token).cloned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_support::TestDatabase;
    use actix_web::cookie::Cookie;
    use actix_web::test::TestRequest;

    #[actix_web::test]
    async fn extractor_uses_a_persisted_session_and_rejects_unknown_tokens() {
        let database = TestDatabase::new();
        let service = Data::new(UserService::new(database.pool.clone()));
        let user = service.get_by_name(&"admin".to_string()).unwrap();
        let token = service.create_session(user.id).unwrap();
        let valid_request = TestRequest::default()
            .app_data(service.clone())
            .cookie(Cookie::new("session-id", token))
            .to_http_request();
        let current = AuthedUser::extract(&valid_request).await.unwrap();
        assert_eq!(current.0.username, "admin");

        let unknown_request = TestRequest::default()
            .app_data(service)
            .cookie(Cookie::new("session-id", "unknown"))
            .to_http_request();
        assert!(matches!(
            AuthedUser::extract(&unknown_request).await,
            Err(KError::Unauthorized)
        ));
    }
}
