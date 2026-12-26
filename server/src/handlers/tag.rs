use crate::common::response::{KError, Success};
use crate::handlers::session::AuthedUser;
use crate::service::tag_service::{TagDefinition, TagService};
use crate::service::user_service::UserRole;
use actix_web::{Responder, web};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct CreateTagRequest {
    pub name: String,
    pub parent_id: Option<i64>,
    #[serde(default)]
    pub aliases: Option<Vec<String>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdateTagParentsBatchRequest {
    pub tag_ids: Vec<i64>,
    #[serde(deserialize_with = "required_batch_parent")]
    pub parent_id: Option<i64>,
}
fn required_batch_parent<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<i64>, D::Error> {
    Option::<i64>::deserialize(d)
}

pub async fn update_tag_parents_batch(
    service: web::Data<TagService>,
    form: web::Json<UpdateTagParentsBatchRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::USER {
        return Err(KError::Forbidden);
    }
    service.update_parents_batch(
        &form.tag_ids,
        form.parent_id,
        current.0.id,
        current.0.role >= UserRole::MANAGER,
    )?;
    Success::empty()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MergeTagsRequest {
    pub tag_ids: Vec<i64>,
    pub target_tag_id: i64,
}
pub async fn merge_tags(
    service: web::Data<TagService>,
    form: web::Json<MergeTagsRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::USER {
        return Err(KError::Forbidden);
    }
    service.merge_tags(
        &form.tag_ids,
        form.target_tag_id,
        current.0.id,
        current.0.role >= UserRole::MANAGER,
    )?;
    Success::empty()
}

#[derive(Deserialize)]
pub struct UpdateTagDefinitionRequest {
    #[serde(flatten)]
    pub definition: TagDefinition,
    pub expected: TagDefinition,
}
#[derive(Deserialize)]
pub struct AppendTagAliasRequest {
    pub alias: String,
}
#[derive(Deserialize)]
pub struct MatchTagsRequest {
    pub terms: Vec<String>,
}

#[derive(Deserialize)]
pub struct CoverListRequest {
    pub tag_ids: Vec<i64>,
}
#[derive(Deserialize)]
pub struct SetCoverRequest {
    #[serde(deserialize_with = "required_batch_parent")]
    pub item_id: Option<i64>,
}

pub async fn list_tag_covers(
    service: web::Data<TagService>,
    form: web::Json<CoverListRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }
    let covers = web::block(move || service.covers(&form.tag_ids))
        .await
        .map_err(|e| KError::InternalServerError(e.to_string()))??;
    Success::json(covers)
}
pub async fn set_tag_cover(
    service: web::Data<TagService>,
    id: web::Path<i64>,
    form: web::Json<SetCoverRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    ensure_tag_manage_permission(&service, *id, &current)?;
    service.set_cover(*id, form.item_id)?;
    Success::empty()
}

pub async fn update_tag_definition(
    service: web::Data<TagService>,
    id: web::Path<i64>,
    form: web::Json<UpdateTagDefinitionRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    ensure_tag_manage_permission(&service, *id, &current)?;
    let form = form.into_inner();
    service.update_definition(*id, form.definition, form.expected)?;
    Success::empty()
}
pub async fn append_tag_alias(
    service: web::Data<TagService>,
    id: web::Path<i64>,
    form: web::Json<AppendTagAliasRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    ensure_tag_manage_permission(&service, *id, &current)?;
    service.append_alias(*id, &form.alias)?;
    Success::empty()
}
pub async fn match_tags(
    service: web::Data<TagService>,
    form: web::Json<MatchTagsRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }
    Success::json(service.match_terms(&form.terms)?)
}

fn ensure_tag_manage_permission(
    tag_service: &TagService,
    tag_id: i64,
    current: &AuthedUser,
) -> Result<(), KError> {
    match current.0.role {
        UserRole::ADMIN | UserRole::MANAGER => Ok(()),
        UserRole::USER => {
            if tag_service.get_tag_creator_by_id(tag_id)? != current.0.id {
                return Err(KError::Forbidden);
            }
            Ok(())
        }
        _ => Err(KError::Forbidden),
    }
}

pub async fn create_tag(
    tag_service: web::Data<TagService>,
    form: web::Json<CreateTagRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::USER {
        return Err(KError::Forbidden);
    }
    let name = form.name.trim();
    if name.is_empty() {
        return Err(KError::BadRequest("Tag name is required".into()));
    }
    tag_service.insert_tag_with_aliases(
        name,
        form.parent_id,
        current.0.id,
        form.aliases.as_deref(),
    )?;
    Success::empty()
}

pub async fn list_tags(
    tag_service: web::Data<TagService>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::VISITOR {
        return Err(KError::Forbidden);
    }

    let tags = tag_service.list_tags()?;
    Success::json(tags)
}

pub async fn delete_tag(
    tag_service: web::Data<TagService>,
    tag_id: web::Path<i64>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    let id = tag_id.into_inner();
    ensure_tag_manage_permission(&tag_service, id, &current)?;
    tag_service.soft_delete_tag(id)?;
    Success::empty()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::session::Session;
    use crate::test_support::TestDatabase;
    use std::sync::Arc;

    fn authed(id: i32, role: UserRole) -> AuthedUser {
        AuthedUser(Arc::new(Session {
            id,
            username: format!("user-{id}"),
            role,
        }))
    }

    fn rename_request(old_name: &str, new_name: &str) -> web::Json<UpdateTagDefinitionRequest> {
        let expected = TagDefinition {
            name: old_name.into(),
            parent_id: None,
            aliases: vec![],
        };
        let mut definition = expected.clone();
        definition.name = new_name.into();
        web::Json(UpdateTagDefinitionRequest {
            definition,
            expected,
        })
    }

    #[actix_web::test]
    async fn cover_endpoints_enforce_permissions_and_explicit_item_id() {
        let db = TestDatabase::new();
        let tag = db.insert_tag("cover-permissions");
        let item = db.insert_item("cover", crate::common::file_type::FileType::PNG);
        db.bind_tag(item, tag);
        let service = web::Data::new(TagService::new(db.pool.clone()));
        assert!(matches!(
            list_tag_covers(
                service.clone(),
                web::Json(CoverListRequest { tag_ids: vec![tag] }),
                authed(1, UserRole::UNKNOWN)
            )
            .await,
            Err(KError::Forbidden)
        ));
        assert!(matches!(
            set_tag_cover(
                service.clone(),
                web::Path::from(tag),
                web::Json(SetCoverRequest {
                    item_id: Some(item)
                }),
                authed(2, UserRole::USER)
            )
            .await,
            Err(KError::Forbidden)
        ));
        assert!(
            set_tag_cover(
                service,
                web::Path::from(tag),
                web::Json(SetCoverRequest {
                    item_id: Some(item)
                }),
                authed(1, UserRole::USER)
            )
            .await
            .is_ok()
        );
        assert!(serde_json::from_value::<SetCoverRequest>(serde_json::json!({})).is_err());
        assert!(
            serde_json::from_value::<SetCoverRequest>(serde_json::json!({"item_id":null})).is_ok()
        );
    }

    #[actix_web::test]
    async fn alias_and_definition_endpoints_enforce_ownership_and_request_contract() {
        let database = TestDatabase::new();
        let service = web::Data::new(TagService::new(database.pool.clone()));
        service.insert_tag("owned", None, 10).unwrap();
        let id = service.get_tag_id_by_name("owned").unwrap().unwrap();
        for (user, role, allowed) in [
            (11, UserRole::USER, false),
            (10, UserRole::VISITOR, false),
            (10, UserRole::USER, true),
            (11, UserRole::MANAGER, true),
            (12, UserRole::ADMIN, true),
        ] {
            let result = append_tag_alias(
                service.clone(),
                web::Path::from(id),
                web::Json(AppendTagAliasRequest {
                    alias: format!("alias-{user}"),
                }),
                authed(user, role),
            )
            .await;
            assert_eq!(result.is_ok(), allowed);
        }
        let expected = TagDefinition {
            name: "owned".into(),
            parent_id: None,
            aliases: service.list_tags().unwrap()[0].aliases.clone(),
        };
        let form = UpdateTagDefinitionRequest {
            definition: TagDefinition {
                name: "updated".into(),
                ..expected.clone()
            },
            expected,
        };
        assert!(
            update_tag_definition(
                service.clone(),
                web::Path::from(id),
                web::Json(form),
                authed(11, UserRole::USER)
            )
            .await
            .is_err()
        );
        assert_eq!(service.list_tags().unwrap()[0].name, "owned");
        assert!(matches!(
            match_tags(
                service.clone(),
                web::Json(MatchTagsRequest {
                    terms: vec!["owned".into()]
                }),
                authed(1, UserRole::UNKNOWN)
            )
            .await,
            Err(KError::Forbidden)
        ));
        assert!(
            match_tags(
                service,
                web::Json(MatchTagsRequest {
                    terms: vec!["owned".into()]
                }),
                authed(1, UserRole::VISITOR)
            )
            .await
            .is_ok()
        );
        let full = serde_json::json!({"name":"x", "parent_id":null, "aliases":["a"], "expected":{"name":"old", "parent_id":null, "aliases":[]}});
        assert!(serde_json::from_value::<UpdateTagDefinitionRequest>(full).is_ok());
        let missing_parent = serde_json::json!({"name":"x", "aliases":[]});
        assert!(serde_json::from_value::<TagDefinition>(missing_parent).is_err());
    }

    #[actix_web::test]
    async fn merge_endpoint_enforces_role_and_ownership() {
        for (user, role, allowed) in [
            (1, UserRole::VISITOR, false),
            (2, UserRole::USER, false),
            (1, UserRole::USER, true),
            (2, UserRole::MANAGER, true),
            (2, UserRole::ADMIN, true),
        ] {
            let db = TestDatabase::new();
            let a = db.insert_tag("a");
            let b = db.insert_tag("b");
            let service = web::Data::new(TagService::new(db.pool.clone()));
            let result = merge_tags(
                service,
                web::Json(MergeTagsRequest {
                    tag_ids: vec![a, b],
                    target_tag_id: a,
                }),
                authed(user, role),
            )
            .await;
            assert_eq!(result.is_ok(), allowed);
        }
    }

    #[actix_web::test]
    async fn batch_parent_endpoint_checks_roles_and_requires_explicit_parent() {
        let database = TestDatabase::new();
        let service = web::Data::new(TagService::new(database.pool.clone()));
        service.insert_tag("owned", None, 10).unwrap();
        let id = service.get_tag_id_by_name("owned").unwrap().unwrap();
        for (user, role, allowed) in [
            (10, UserRole::VISITOR, false),
            (11, UserRole::USER, false),
            (10, UserRole::USER, true),
            (20, UserRole::MANAGER, true),
            (20, UserRole::ADMIN, true),
        ] {
            let result = update_tag_parents_batch(
                service.clone(),
                web::Json(UpdateTagParentsBatchRequest {
                    tag_ids: vec![id],
                    parent_id: None,
                }),
                authed(user, role),
            )
            .await;
            assert_eq!(result.is_ok(), allowed);
        }
        assert!(
            serde_json::from_value::<UpdateTagParentsBatchRequest>(
                serde_json::json!({"tag_ids": [id]})
            )
            .is_err()
        );
        assert!(
            serde_json::from_value::<UpdateTagParentsBatchRequest>(
                serde_json::json!({"tag_ids": [id], "parent_id": null})
            )
            .is_ok()
        );
    }

    #[actix_web::test]
    async fn tag_creation_validates_role_and_trimmed_name() {
        let database = TestDatabase::new();
        let service = web::Data::new(TagService::new(database.pool.clone()));
        let request = || {
            web::Json(CreateTagRequest {
                name: " topic ".into(),
                parent_id: None,
                aliases: None,
            })
        };

        let denied = create_tag(service.clone(), request(), authed(2, UserRole::VISITOR)).await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        let blank = create_tag(
            service.clone(),
            web::Json(CreateTagRequest {
                name: "   ".into(),
                parent_id: None,
                aliases: None,
            }),
            authed(3, UserRole::USER),
        )
        .await;
        assert!(matches!(blank, Err(KError::BadRequest(_))));

        assert!(
            create_tag(service.clone(), request(), authed(3, UserRole::USER))
                .await
                .is_ok()
        );
        assert!(service.get_tag_id_by_name("topic").unwrap().is_some());
    }

    #[actix_web::test]
    async fn users_only_manage_their_own_tags_while_managers_can_manage_any_tag() {
        let database = TestDatabase::new();
        let service = web::Data::new(TagService::new(database.pool.clone()));
        service.insert_tag("owned", None, 10).unwrap();
        let tag_id = service.get_tag_id_by_name("owned").unwrap().unwrap();

        let denied = update_tag_definition(
            service.clone(),
            web::Path::from(tag_id),
            rename_request("owned", "denied"),
            authed(11, UserRole::USER),
        )
        .await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        assert!(
            update_tag_definition(
                service.clone(),
                web::Path::from(tag_id),
                rename_request("owned", "owner-update"),
                authed(10, UserRole::USER),
            )
            .await
            .is_ok()
        );
        assert!(
            update_tag_definition(
                service.clone(),
                web::Path::from(tag_id),
                rename_request("owner-update", "manager-update"),
                authed(20, UserRole::MANAGER),
            )
            .await
            .is_ok()
        );
        assert_eq!(
            service.get_tag_id_by_name("manager-update").unwrap(),
            Some(tag_id)
        );

        let delete_denied = delete_tag(
            service.clone(),
            web::Path::from(tag_id),
            authed(11, UserRole::USER),
        )
        .await;
        assert!(matches!(delete_denied, Err(KError::Forbidden)));
    }

    #[actix_web::test]
    async fn tag_listing_requires_visitor_role() {
        let database = TestDatabase::new();
        let service = web::Data::new(TagService::new(database.pool.clone()));

        assert!(matches!(
            list_tags(service.clone(), authed(1, UserRole::UNKNOWN)).await,
            Err(KError::Forbidden)
        ));
        assert!(
            list_tags(service, authed(2, UserRole::VISITOR))
                .await
                .is_ok()
        );
    }

    #[actix_web::test]
    async fn tag_handlers_reject_invalid_parents_and_name_conflicts() {
        let database = TestDatabase::new();
        let service = web::Data::new(TagService::new(database.pool.clone()));
        service.insert_tag("first", None, 10).unwrap();
        service.insert_tag("second", None, 10).unwrap();
        let first = service.get_tag_id_by_name("first").unwrap().unwrap();

        let invalid_parent = create_tag(
            service.clone(),
            web::Json(CreateTagRequest {
                name: "orphan".into(),
                parent_id: Some(i64::MAX),
                aliases: None,
            }),
            authed(10, UserRole::USER),
        )
        .await;
        assert!(matches!(invalid_parent, Err(KError::BadRequest(_))));

        let duplicate = create_tag(
            service.clone(),
            web::Json(CreateTagRequest {
                name: " first ".into(),
                parent_id: None,
                aliases: None,
            }),
            authed(10, UserRole::USER),
        )
        .await;
        assert!(matches!(duplicate, Err(KError::BadRequest(_))));

        let rename_conflict = update_tag_definition(
            service,
            web::Path::from(first),
            rename_request("first", "second"),
            authed(10, UserRole::USER),
        )
        .await;
        assert!(matches!(rename_conflict, Err(KError::BadRequest(_))));
    }
}
