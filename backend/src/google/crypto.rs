// SPDX-License-Identifier: AGPL-3.0-or-later
//! AES-256-GCM for refresh tokens at rest (plan 4.3, D9).
//!
//! Stored layout: `nonce (12 bytes) || ciphertext || tag (16 bytes)`. A fresh
//! random nonce is drawn for every encryption. The key comes from
//! `GOOGLE_TOKEN_KEY` and never touches the database.
//!
//! The owner's user id is bound in as associated data ([`token_aad`]): a blob
//! copied onto another user's row does not decrypt, so someone with write
//! access to the database cannot hand one teacher's Google token to another.

use aes_gcm::aead::{Aead, KeyInit, Payload};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;
use uuid::Uuid;

const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CryptoError {
    #[error("encryption failed")]
    Encrypt,
    /// Wrong key, wrong owner, tampered data or truncated blob. Deliberately
    /// not more specific.
    #[error("decryption failed")]
    Decrypt,
}

/// Associated data for a refresh token owned by `user_id`.
pub fn token_aad(user_id: Uuid) -> Vec<u8> {
    format!("afifa-google-refresh-token:{user_id}").into_bytes()
}

pub fn encrypt(key: &[u8; 32], plaintext: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, Payload { msg: plaintext, aad })
        .map_err(|_| CryptoError::Encrypt)?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt(key: &[u8; 32], blob: &[u8], aad: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if blob.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::Decrypt);
    }
    let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    cipher
        .decrypt(Nonce::from_slice(nonce_bytes), Payload { msg: ciphertext, aad })
        .map_err(|_| CryptoError::Decrypt)
}

/// Encrypts `user_id`'s refresh token.
pub fn encrypt_str(key: &[u8; 32], user_id: Uuid, plaintext: &str) -> Result<Vec<u8>, CryptoError> {
    encrypt(key, plaintext.as_bytes(), &token_aad(user_id))
}

/// Decrypts a refresh token stored for `user_id`.
pub fn decrypt_str(key: &[u8; 32], user_id: Uuid, blob: &[u8]) -> Result<String, CryptoError> {
    let bytes = decrypt(key, blob, &token_aad(user_id))?;
    String::from_utf8(bytes).map_err(|_| CryptoError::Decrypt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random_key() -> [u8; 32] {
        let mut k = [0u8; 32];
        rand::thread_rng().fill_bytes(&mut k);
        k
    }

    #[test]
    fn round_trip() {
        let key = random_key();
        let user = Uuid::new_v4();
        let token = "1//0g-refresh-token-example";
        let blob = encrypt_str(&key, user, token).unwrap();
        assert_eq!(blob.len(), NONCE_LEN + token.len() + TAG_LEN);
        assert_eq!(decrypt_str(&key, user, &blob).unwrap(), token);
    }

    #[test]
    fn same_plaintext_gives_different_blobs() {
        let key = random_key();
        let user = Uuid::new_v4();
        let a = encrypt_str(&key, user, "same").unwrap();
        let b = encrypt_str(&key, user, "same").unwrap();
        assert_ne!(a, b, "nonce must be random per record");
    }

    #[test]
    fn tampering_is_detected() {
        let key = random_key();
        let user = Uuid::new_v4();
        let mut blob = encrypt_str(&key, user, "secret token").unwrap();
        // Flip one bit in the ciphertext, then in the tag, then in the nonce.
        for idx in [NONCE_LEN + 2, blob.len() - 1, 0] {
            let mut copy = blob.clone();
            copy[idx] ^= 0x01;
            assert_eq!(decrypt_str(&key, user, &copy), Err(CryptoError::Decrypt), "index {idx}");
        }
        blob.truncate(NONCE_LEN + TAG_LEN - 1);
        assert_eq!(decrypt_str(&key, user, &blob), Err(CryptoError::Decrypt));
    }

    #[test]
    fn wrong_key_fails() {
        let user = Uuid::new_v4();
        let blob = encrypt_str(&random_key(), user, "secret token").unwrap();
        assert_eq!(decrypt_str(&random_key(), user, &blob), Err(CryptoError::Decrypt));
    }

    #[test]
    fn a_blob_moved_to_another_user_does_not_decrypt() {
        let key = random_key();
        let owner = Uuid::new_v4();
        let blob = encrypt_str(&key, owner, "secret token").unwrap();
        assert_eq!(decrypt_str(&key, Uuid::new_v4(), &blob), Err(CryptoError::Decrypt));
        // Without associated data (the old format) it does not decrypt either.
        assert_eq!(decrypt(&key, &blob, b""), Err(CryptoError::Decrypt));
        assert_eq!(decrypt_str(&key, owner, &blob).unwrap(), "secret token");
    }
}
