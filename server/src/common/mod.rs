pub(crate) mod credential_cipher;
pub(crate) mod credential_fields;
pub(crate) mod env;
pub(crate) mod file_type;
pub(crate) mod permission;
pub(crate) mod response;

use rand::Rng;
use rand::distr::Alphanumeric;
use sha2::{Digest, Sha256};

pub fn hash_password(password: &str) -> String {
    let salt = generate_random_letters(5);
    let mut hasher = Sha256::new();
    hasher.update(password.as_bytes());
    hasher.update(salt.as_bytes());
    format!("{:x}.{}", hasher.finalize(), salt)
}

pub fn check_password(input_password: &str, target_password: &str) -> bool {
    let Some((expected_hash, salt)) = target_password.split_once('.') else {
        return false;
    };
    let mut hasher = Sha256::new();
    hasher.update(input_password.as_bytes());
    hasher.update(salt.as_bytes());
    format!("{:x}", hasher.finalize()) == expected_hash
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_hashes_validate_only_the_original_password() {
        let hash = hash_password("correct horse");
        assert!(check_password("correct horse", &hash));
        assert!(!check_password("wrong", &hash));
    }

    #[test]
    fn password_hashes_use_independent_salts() {
        assert_ne!(hash_password("same"), hash_password("same"));
    }

    #[test]
    fn malformed_password_hashes_are_rejected_without_panicking() {
        assert!(!check_password("password", "malformed"));
        assert!(!check_password("password", ""));
    }
}

fn generate_random_letters(len: usize) -> String {
    let rng = rand::rng();
    rng.sample_iter(&Alphanumeric)
        .filter(|c| c.is_ascii_alphabetic())
        .take(len)
        .map(char::from)
        .collect()
}
