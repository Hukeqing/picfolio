use crate::common::response::{KError, Success};
use crate::handlers::session::AuthedUser;
use crate::import::eagle::{check_eagle_import, validate_eagle_library};
use crate::service::user_service::UserRole;
use actix_web::{Responder, web};
use serde::Deserialize;
use std::path::PathBuf;

#[derive(Deserialize)]
pub struct EagleImportRequest {
    pub root_dir: String,
    pub folder_prefix: Option<String>,
    #[serde(default)]
    pub skip_tag_import: bool,
}

pub async fn check_import_eagle(
    req: web::Json<EagleImportRequest>,
    current: AuthedUser,
) -> Result<impl Responder, KError> {
    if current.0.role < UserRole::ADMIN {
        return Err(KError::Forbidden);
    }

    let root_dir = PathBuf::from(req.root_dir.trim());
    validate_eagle_library(&root_dir)?;

    let prefix = req
        .folder_prefix
        .as_deref()
        .map(|v| v.trim())
        .filter(|v| !v.is_empty());
    let stats = check_eagle_import(&root_dir, prefix, req.skip_tag_import)?;
    Success::json(stats)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handlers::session::Session;
    use crate::test_support::TestDatabase;
    use serde_json::json;
    use std::fs;
    use std::sync::Arc;

    fn authed(role: UserRole) -> AuthedUser {
        AuthedUser(Arc::new(Session {
            id: role as i32,
            username: "test-user".into(),
            role,
        }))
    }

    #[actix_web::test]
    async fn eagle_check_requires_admin_and_an_existing_library() {
        let database = TestDatabase::new();
        let root = database.config().storage_root().join("empty.library");
        fs::create_dir_all(root.join("images")).unwrap();
        fs::write(
            root.join("metadata.json"),
            serde_json::to_vec(&json!({"folders": [], "tagsGroups": []})).unwrap(),
        )
        .unwrap();
        let request = |path: &std::path::Path| {
            web::Json(EagleImportRequest {
                root_dir: path.to_string_lossy().into_owned(),
                folder_prefix: Some("  ".into()),
                skip_tag_import: false,
            })
        };

        let denied = check_import_eagle(request(&root), authed(UserRole::MANAGER)).await;
        assert!(matches!(denied, Err(KError::Forbidden)));

        let missing = root.join("missing");
        let invalid = check_import_eagle(request(&missing), authed(UserRole::ADMIN)).await;
        assert!(matches!(invalid, Err(KError::BadRequest(_))));

        assert!(
            check_import_eagle(request(&root), authed(UserRole::ADMIN))
                .await
                .is_ok()
        );
    }
}
