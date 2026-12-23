use super::session::AuthedUser;
use crate::{
    common::response::{KError, Success},
    service::{
        similarity::{Decision, Query, Similarity},
        user_service::UserRole,
    },
};
use actix_web::{Responder, web};
pub async fn list(
    service: web::Data<Similarity>,
    query: web::Query<Query>,
    user: AuthedUser,
) -> Result<impl Responder, KError> {
    if user.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }
    Success::json(
        web::block(move || service.list(query.into_inner()))
            .await
            .map_err(|e| e.to_string())??,
    )
}
pub async fn decide(
    service: web::Data<Similarity>,
    form: web::Json<Decision>,
    user: AuthedUser,
) -> Result<impl Responder, KError> {
    if user.0.role < UserRole::MANAGER {
        return Err(KError::Forbidden);
    }
    let actor = user.0.id;
    web::block(move || service.decide(form.into_inner(), actor))
        .await
        .map_err(|e| e.to_string())??;
    Success::json(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{handlers::session::Session, test_support::TestDatabase};
    fn user(role: UserRole) -> AuthedUser {
        AuthedUser(std::sync::Arc::new(Session {
            id: 1,
            username: "test".into(),
            role,
        }))
    }
    #[actix_web::test]
    async fn search_and_decision_roles() {
        let db = TestDatabase::new();
        let s = web::Data::new(Similarity::new(db.pool.clone()));
        assert!(matches!(
            list(
                s.clone(),
                web::Query(Query::default()),
                user(UserRole::UNKNOWN)
            )
            .await,
            Err(KError::Forbidden)
        ));
        assert!(
            list(
                s.clone(),
                web::Query(Query::default()),
                user(UserRole::VISITOR)
            )
            .await
            .is_ok()
        );
        let d = Decision {
            action: "keep".into(),
            ids: vec![1, 2],
            keep: Some(1),
            revision: 0,
            minimum: 70,
        };
        assert!(matches!(
            decide(s, web::Json(d), user(UserRole::USER)).await,
            Err(KError::Forbidden)
        ));
    }
}
