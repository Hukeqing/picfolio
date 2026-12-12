//! Shared credential envelope. Keep v1 encoding and caller-provided AAD stable:
//! existing Pixiv cookies bind the owner bytes, Telegram tokens bind `telegram:{id}`.
use super::response::KError;
use ring::{
    aead::{self, Aad, LessSafeKey, Nonce, UnboundKey},
    rand::{SecureRandom, SystemRandom},
};
use sha2::{Digest, Sha256};
use std::sync::Arc;

#[derive(Clone)]
pub struct CredentialCipher {
    key: Arc<[u8; 32]>,
}
impl CredentialCipher {
    pub fn new(secret: &str) -> Result<Self, KError> {
        if secret.trim().len() < 16 {
            return Err(failure(
                "Credential encryption key must contain at least 16 characters",
            ));
        }
        // Hash the original bytes, including whitespace, for legacy compatibility.
        Ok(Self {
            key: Arc::new(Sha256::digest(secret.as_bytes()).into()),
        })
    }
    pub fn encrypt(&self, aad: &[u8], plaintext: &str) -> Result<String, KError> {
        let mut nonce = [0u8; 12];
        SystemRandom::new()
            .fill(&mut nonce)
            .map_err(|_| failure("Could not generate credential nonce"))?;
        let mut bytes = plaintext.as_bytes().to_vec();
        self.aead_key()?
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                &mut bytes,
            )
            .map_err(|_| failure("Could not encrypt credential"))?;
        Ok(format!("v1:{}:{}", hex_encode(&nonce), hex_encode(&bytes)))
    }
    pub fn decrypt(&self, aad: &[u8], stored: &str) -> Result<String, KError> {
        let mut parts = stored.split(':');
        if parts.next() != Some("v1") {
            return Err(failure("Invalid encrypted credential"));
        }
        let nonce: [u8; 12] = hex_decode(parts.next().unwrap_or_default())?
            .try_into()
            .map_err(|_| failure("Invalid credential nonce"))?;
        let mut bytes = hex_decode(parts.next().unwrap_or_default())?;
        if parts.next().is_some() {
            return Err(failure("Invalid encrypted credential"));
        }
        let plaintext = self
            .aead_key()?
            .open_in_place(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(aad),
                &mut bytes,
            )
            .map_err(|_| failure("Could not decrypt credential"))?;
        String::from_utf8(plaintext.to_vec()).map_err(|_| failure("Invalid credential encoding"))
    }
    fn aead_key(&self) -> Result<LessSafeKey, KError> {
        UnboundKey::new(&aead::AES_256_GCM, self.key.as_ref())
            .map(LessSafeKey::new)
            .map_err(|_| failure("Invalid credential encryption key"))
    }
}
fn failure(message: &str) -> KError {
    KError::InternalServerError(message.into())
}
fn hex_encode(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
fn hex_decode(value: &str) -> Result<Vec<u8>, KError> {
    if !value.is_ascii() || value.len() % 2 != 0 {
        return Err(failure("Invalid encrypted credential"));
    }
    value
        .as_bytes()
        .chunks_exact(2)
        .map(|pair| {
            let digit = |byte: u8| (byte as char).to_digit(16).map(|v| v as u8);
            Ok(
                digit(pair[0]).ok_or_else(|| failure("Invalid encrypted credential"))? * 16
                    + digit(pair[1]).ok_or_else(|| failure("Invalid encrypted credential"))?,
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    const SECRET: &str = "test-credential-secret-key";
    #[test]
    fn encrypts_with_unique_nonces_and_authenticates_identity_key_and_contents() {
        let cipher = CredentialCipher::new(SECRET).unwrap();
        let first = cipher.encrypt(b"telegram:1", "test-token").unwrap();
        let second = cipher.encrypt(b"telegram:1", "test-token").unwrap();
        assert_ne!(first, second);
        assert!(!first.contains("test-token"));
        assert_eq!(cipher.decrypt(b"telegram:1", &first).unwrap(), "test-token");
        assert!(cipher.decrypt(b"telegram:2", &first).is_err());
        assert!(
            CredentialCipher::new("different-credential-key")
                .unwrap()
                .decrypt(b"telegram:1", &first)
                .is_err()
        );
        let mut tampered = first.into_bytes();
        let last = tampered.last_mut().unwrap();
        *last = if *last == b'0' { b'1' } else { b'0' };
        assert!(
            cipher
                .decrypt(b"telegram:1", &String::from_utf8(tampered).unwrap())
                .is_err()
        );
    }
    #[test]
    fn rejects_invalid_keys_and_malformed_envelopes_without_panicking() {
        assert!(CredentialCipher::new("short").is_err());
        assert!(CredentialCipher::new("                     ").is_err());
        let cipher = CredentialCipher::new(SECRET).unwrap();
        for stored in [
            "",
            "v2:00:00",
            "v1:00:00",
            "v1:000000000000000000000000:gg",
            "v1:000000000000000000000000:€x",
            "v1:000000000000000000000000::extra",
        ] {
            assert!(cipher.decrypt(b"test", stored).is_err(), "{stored}");
        }
    }
    #[test]
    fn reads_legacy_pixiv_and_telegram_v1_envelopes_with_unchanged_key_derivation() {
        // Build legacy envelopes directly with ring, without using the new writer.
        let secret = "  legacy-credential-secret  ";
        let cipher = CredentialCipher::new(secret).unwrap();
        for aad in [1_i32.to_be_bytes().to_vec(), b"telegram:19".to_vec()] {
            let key: [u8; 32] = Sha256::digest(secret.as_bytes()).into();
            let legacy = LessSafeKey::new(UnboundKey::new(&aead::AES_256_GCM, &key).unwrap());
            let nonce = [7u8; 12];
            let mut encrypted = b"legacy-secret".to_vec();
            legacy
                .seal_in_place_append_tag(
                    Nonce::assume_unique_for_key(nonce),
                    Aad::from(aad.as_slice()),
                    &mut encrypted,
                )
                .unwrap();
            let stored = format!("v1:{}:{}", hex_encode(&nonce), hex_encode(&encrypted));
            assert_eq!(cipher.decrypt(&aad, &stored).unwrap(), "legacy-secret");
            // The shared writer also remains readable by the previous primitive.
            let stored = cipher.encrypt(&aad, "new-secret").unwrap();
            let parts: Vec<_> = stored.split(':').collect();
            let nonce: [u8; 12] = hex_decode(parts[1]).unwrap().try_into().unwrap();
            let mut bytes = hex_decode(parts[2]).unwrap();
            assert_eq!(
                legacy
                    .open_in_place(
                        Nonce::assume_unique_for_key(nonce),
                        Aad::from(aad.as_slice()),
                        &mut bytes
                    )
                    .unwrap(),
                b"new-secret"
            );
        }
    }
}
