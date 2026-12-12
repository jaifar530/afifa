// SPDX-License-Identifier: AGPL-3.0-or-later
//! AES-256-GCM for refresh tokens at rest (plan 4.3, D9).
//!
//! Stored layout: `nonce (12 bytes) || ciphertext || tag (16 bytes)`. A fresh
//! random nonce is drawn for every encryption. The key comes from
//! `GOOGLE_TOKEN_KEY` and never touches the database.

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Key, Nonce};
use rand::RngCore;

const NONCE_LEN: usize = 12;
const TAG_LEN: usize = 16;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum CryptoError {
    #[error("encryption failed")]
    Encrypt,
    /// Wrong key, tampered data or truncated blob. Deliberately not more specific.
    #[error("decryption failed")]
    Decrypt,
}

pub fn encrypt(key: &[u8; 32], plaintext: &[u8]) -> Result<Vec<u8>, CryptoError> {
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    let mut nonce_bytes = [0u8; NONCE_LEN];
    rand::thread_rng().fill_bytes(&mut nonce_bytes);
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(nonce, plaintext)
        .map_err(|_| CryptoError::Encrypt)?;
    let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
    out.extend_from_slice(&nonce_bytes);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

pub fn decrypt(key: &[u8; 32], blob: &[u8]) -> Result<Vec<u8>, CryptoError> {
    if blob.len() < NONCE_LEN + TAG_LEN {
        return Err(CryptoError::Decrypt);
    }
    let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
    let cipher = Aes256Gcm::new(Key::<Aes256Gcm>::from_slice(key));
    cipher
        .decrypt(Nonce::from_slice(nonce_bytes), ciphertext)
        .map_err(|_| CryptoError::Decrypt)
}

pub fn encrypt_str(key: &[u8; 32], plaintext: &str) -> Result<Vec<u8>, CryptoError> {
    encrypt(key, plaintext.as_bytes())
}

pub fn decrypt_str(key: &[u8; 32], blob: &[u8]) -> Result<String, CryptoError> {
    let bytes = decrypt(key, blob)?;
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
        let token = "1//0g-refresh-token-example";
        let blob = encrypt_str(&key, token).unwrap();
        assert_eq!(blob.len(), NONCE_LEN + token.len() + TAG_LEN);
        assert_eq!(decrypt_str(&key, &blob).unwrap(), token);
    }

    #[test]
    fn same_plaintext_gives_different_blobs() {
        let key = random_key();
        let a = encrypt_str(&key, "same").unwrap();
        let b = encrypt_str(&key, "same").unwrap();
        assert_ne!(a, b, "nonce must be random per record");
    }

    #[test]
    fn tampering_is_detected() {
        let key = random_key();
        let mut blob = encrypt_str(&key, "secret token").unwrap();
        // Flip one bit in the ciphertext, then in the tag, then in the nonce.
        for idx in [NONCE_LEN + 2, blob.len() - 1, 0] {
            let mut copy = blob.clone();
            copy[idx] ^= 0x01;
            assert_eq!(decrypt(&key, &copy), Err(CryptoError::Decrypt), "index {idx}");
        }
        blob.truncate(NONCE_LEN + TAG_LEN - 1);
        assert_eq!(decrypt(&key, &blob), Err(CryptoError::Decrypt));
    }

    #[test]
    fn wrong_key_fails() {
        let blob = encrypt_str(&random_key(), "secret token").unwrap();
        assert_eq!(decrypt(&random_key(), &blob), Err(CryptoError::Decrypt));
    }
}
