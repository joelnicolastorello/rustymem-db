//! Passphrase sealing of migration bundles: Argon2id derives the key, XChaCha20-Poly1305 seals.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, KeyInit, Payload};
use chacha20poly1305::{XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

const MAGIC: &[u8; 16] = b"RUSTYMEM-BUNDLE\0";
const FORMAT: u8 = 1;
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const TAG_LEN: usize = 16;
const KEY_LEN: usize = 32;
const HEADER_LEN: usize = MAGIC.len() + 1 + 12 + SALT_LEN + NONCE_LEN;
const MEMORY_KIB: u32 = 64 * 1024;
const PASSES: u32 = 3;
const LANES: u32 = 1;
const MAX_MEMORY_KIB: u32 = 1024 * 1024;
const MAX_PASSES: u32 = 16;
const MAX_LANES: u32 = 16;

/// Why a bundle could not be sealed or opened; no variant carries secret data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SealError {
    NotABundle,
    UnsupportedFormat,
    WrongPassphraseOrDamaged,
    Random,
    KeyDerivation,
}

/// Key derivation settings stored in the header, so they can change in later formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Cost {
    memory_kib: u32,
    passes: u32,
    lanes: u32,
}

/// Seals the plain bytes with a key derived from the passphrase.
pub(super) fn seal(plain: &[u8], passphrase: &[u8]) -> Result<Vec<u8>, SealError> {
    let mut salt = [0_u8; SALT_LEN];
    let mut nonce = [0_u8; NONCE_LEN];
    getrandom::fill(&mut salt).map_err(|_| SealError::Random)?;
    getrandom::fill(&mut nonce).map_err(|_| SealError::Random)?;
    let cost = Cost {
        memory_kib: MEMORY_KIB,
        passes: PASSES,
        lanes: LANES,
    };
    let header = header(cost, &salt, &nonce);
    let key = derive(passphrase, &salt, cost)?;
    let cipher =
        XChaCha20Poly1305::new_from_slice(key.as_slice()).map_err(|_| SealError::KeyDerivation)?;
    let sealed = cipher
        .encrypt(
            XNonce::from_slice(&nonce),
            Payload {
                msg: plain,
                aad: &header,
            },
        )
        .map_err(|_| SealError::WrongPassphraseOrDamaged)?;
    let mut out = Vec::with_capacity(header.len() + sealed.len());
    out.extend_from_slice(&header);
    out.extend_from_slice(&sealed);
    Ok(out)
}

/// Opens a sealed bundle; a wrong passphrase and a changed byte give the same error.
pub(super) fn open(sealed: &[u8], passphrase: &[u8]) -> Result<Zeroizing<Vec<u8>>, SealError> {
    if sealed.len() < HEADER_LEN + TAG_LEN || !sealed.starts_with(MAGIC) {
        return Err(SealError::NotABundle);
    }
    let (header, body) = sealed.split_at(HEADER_LEN);
    let (cost, salt, nonce) = parse_header(header)?;
    let key = derive(passphrase, salt, cost)?;
    let cipher =
        XChaCha20Poly1305::new_from_slice(key.as_slice()).map_err(|_| SealError::KeyDerivation)?;
    cipher
        .decrypt(
            XNonce::from_slice(nonce),
            Payload {
                msg: body,
                aad: header,
            },
        )
        .map(Zeroizing::new)
        .map_err(|_| SealError::WrongPassphraseOrDamaged)
}

// Builds the header: magic, format, cost, salt and nonce; it is authenticated with the body.
fn header(cost: Cost, salt: &[u8; SALT_LEN], nonce: &[u8; NONCE_LEN]) -> Vec<u8> {
    let mut header = Vec::with_capacity(HEADER_LEN);
    header.extend_from_slice(MAGIC);
    header.push(FORMAT);
    for value in [cost.memory_kib, cost.passes, cost.lanes] {
        header.extend_from_slice(&value.to_le_bytes());
    }
    header.extend_from_slice(salt);
    header.extend_from_slice(nonce);
    header
}

// Reads and bounds the header fields, so a crafted file cannot ask for an absurd key derivation.
fn parse_header(header: &[u8]) -> Result<(Cost, &[u8], &[u8]), SealError> {
    let rest = header.get(MAGIC.len()..).ok_or(SealError::NotABundle)?;
    let (&format, rest) = rest.split_first().ok_or(SealError::NotABundle)?;
    if format != FORMAT {
        return Err(SealError::UnsupportedFormat);
    }
    let (numbers, rest) = rest.split_at_checked(12).ok_or(SealError::NotABundle)?;
    let number = |index: usize| {
        numbers
            .get(index * 4..index * 4 + 4)
            .and_then(|bytes| <[u8; 4]>::try_from(bytes).ok())
            .map_or(0, u32::from_le_bytes)
    };
    let cost = Cost {
        memory_kib: number(0),
        passes: number(1),
        lanes: number(2),
    };
    let in_bounds = (8..=MAX_MEMORY_KIB).contains(&cost.memory_kib)
        && (1..=MAX_PASSES).contains(&cost.passes)
        && (1..=MAX_LANES).contains(&cost.lanes);
    if !in_bounds {
        return Err(SealError::UnsupportedFormat);
    }
    let (salt, nonce) = rest
        .split_at_checked(SALT_LEN)
        .ok_or(SealError::NotABundle)?;
    Ok((cost, salt, nonce))
}

// Derives the 32-byte key with Argon2id.
fn derive(
    passphrase: &[u8],
    salt: &[u8],
    cost: Cost,
) -> Result<Zeroizing<[u8; KEY_LEN]>, SealError> {
    let params = Params::new(cost.memory_kib, cost.passes, cost.lanes, Some(KEY_LEN))
        .map_err(|_| SealError::UnsupportedFormat)?;
    let mut key = Zeroizing::new([0_u8; KEY_LEN]);
    Argon2::new(Algorithm::Argon2id, Version::V0x13, params)
        .hash_password_into(passphrase, salt, key.as_mut_slice())
        .map_err(|_| SealError::KeyDerivation)?;
    Ok(key)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_failures() {
        let sealed = seal(b"database and secrets", b"correct horse battery").unwrap();
        assert_eq!(
            open(&sealed, b"correct horse battery").unwrap().as_slice(),
            b"database and secrets"
        );
        assert_eq!(
            open(&sealed, b"wrong passphrase!!").unwrap_err(),
            SealError::WrongPassphraseOrDamaged
        );
        let mut changed = sealed.clone();
        let last = changed.len() - 1;
        changed[last] ^= 1;
        assert_eq!(
            open(&changed, b"correct horse battery").unwrap_err(),
            SealError::WrongPassphraseOrDamaged
        );
        let mut header_changed = sealed.clone();
        header_changed[HEADER_LEN - 1] ^= 1;
        assert_eq!(
            open(&header_changed, b"correct horse battery").unwrap_err(),
            SealError::WrongPassphraseOrDamaged
        );
        assert_eq!(open(b"short", b"x").unwrap_err(), SealError::NotABundle);
        let mut greedy = sealed;
        greedy[17..21].copy_from_slice(&u32::MAX.to_le_bytes());
        assert_eq!(
            open(&greedy, b"correct horse battery").unwrap_err(),
            SealError::UnsupportedFormat
        );
    }

    #[test]
    fn two_seals_differ() {
        let first = seal(b"same", b"pass phrase here").unwrap();
        let second = seal(b"same", b"pass phrase here").unwrap();
        assert_ne!(first, second);
    }
}
