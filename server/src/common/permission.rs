use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AllowedAction {
    ManageChannels,
    ManageSimilarity,
    UploadImage,
    RegisterUser,
    UpdateUserRole,
    UpdateUsername,
    Edit,
    UpdateSourceUrl,
    AddTag,
    BatchAddTag,
    Delete,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allowed_actions_round_trip_with_the_public_snake_case_codes() {
        let actions = [
            (AllowedAction::ManageChannels, "manage_channels"),
            (AllowedAction::UploadImage, "upload_image"),
            (AllowedAction::RegisterUser, "register_user"),
            (AllowedAction::UpdateUserRole, "update_user_role"),
            (AllowedAction::UpdateUsername, "update_username"),
            (AllowedAction::Edit, "edit"),
            (AllowedAction::UpdateSourceUrl, "update_source_url"),
            (AllowedAction::AddTag, "add_tag"),
            (AllowedAction::BatchAddTag, "batch_add_tag"),
            (AllowedAction::Delete, "delete"),
        ];

        for (action, code) in actions {
            assert_eq!(
                serde_json::to_string(&action).unwrap(),
                format!("\"{code}\"")
            );
            assert_eq!(
                serde_json::from_str::<AllowedAction>(&format!("\"{code}\"")).unwrap(),
                action
            );
        }
        assert!(serde_json::from_str::<AllowedAction>("\"unknown\"").is_err());
    }
}
