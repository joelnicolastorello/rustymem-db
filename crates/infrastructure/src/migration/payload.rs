//! Plaintext layout of a bundle: a little-endian u32 length, a JSON header with the secrets, and
//! the bytes of the database file.

use rustymem_application::{AppError, BundleFailure, MigrationPayload, MigrationSecret};
use rustymem_domain::{CredentialName, SecretValue};
use serde::{Deserialize, Serialize};
use zeroize::Zeroizing;

const FORMAT: u32 = 1;
const MAX_HEADER_BYTES: usize = 16 * 1024 * 1024;
const LENGTH_BYTES: usize = 4;
const SQLITE_MAGIC: &[u8] = b"SQLite format 3\0";
// Worst case of one JSON string: every character escaped as six bytes, plus quotes and keys.
const ENTRY_OVERHEAD: usize = 48;

/// The JSON header as it is written.
#[derive(Serialize)]
struct HeaderOut<'a> {
    format: u32,
    secrets: Vec<EntryOut<'a>>,
}

#[derive(Serialize)]
struct EntryOut<'a> {
    name: &'a str,
    secret: &'a str,
}

/// The JSON header as it is read; secrets are wiped on drop.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HeaderIn {
    format: u32,
    secrets: Vec<EntryIn>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryIn {
    name: String,
    secret: Zeroizing<String>,
}

/// Lays out the plaintext; the buffer is sized up front so it never moves and leaves no copies.
pub(super) fn encode(payload: &MigrationPayload) -> Result<Zeroizing<Vec<u8>>, AppError> {
    let header = HeaderOut {
        format: FORMAT,
        secrets: payload
            .secrets
            .iter()
            .map(|entry| EntryOut {
                name: entry.name.as_str(),
                secret: entry.secret.expose(),
            })
            .collect(),
    };
    let json_cap: usize = payload
        .secrets
        .iter()
        .map(|entry| 6 * (entry.name.as_str().len() + entry.secret.expose().len()) + ENTRY_OVERHEAD)
        .sum::<usize>()
        + ENTRY_OVERHEAD;
    let mut plain = Zeroizing::new(Vec::with_capacity(
        LENGTH_BYTES + json_cap + payload.database.len(),
    ));
    plain.extend_from_slice(&[0; LENGTH_BYTES]);
    serde_json::to_writer(&mut *plain, &header).map_err(|error| AppError::Files {
        detail: format!("cannot write the bundle header: {error}"),
    })?;
    let json_len = u32::try_from(plain.len() - LENGTH_BYTES)
        .ok()
        .filter(|len| usize::try_from(*len).is_ok_and(|len| len <= MAX_HEADER_BYTES))
        .ok_or(AppError::Bundle(BundleFailure::NotABundle))?;
    plain[..LENGTH_BYTES].copy_from_slice(&json_len.to_le_bytes());
    plain.extend_from_slice(&payload.database);
    Ok(plain)
}

/// Reads the plaintext back, checking every limit and building the values through the domain.
pub(super) fn decode(plain: &[u8]) -> Result<MigrationPayload, AppError> {
    let (length, rest) = plain
        .split_at_checked(LENGTH_BYTES)
        .ok_or_else(not_a_bundle_error)?;
    let length = <[u8; LENGTH_BYTES]>::try_from(length)
        .map(u32::from_le_bytes)
        .ok()
        .and_then(|length| usize::try_from(length).ok())
        .filter(|length| *length <= MAX_HEADER_BYTES)
        .ok_or_else(not_a_bundle_error)?;
    let (json, database) = rest
        .split_at_checked(length)
        .ok_or_else(not_a_bundle_error)?;
    let header: HeaderIn = serde_json::from_slice(json).map_err(|_| not_a_bundle_error())?;
    if header.format != FORMAT {
        return Err(AppError::Bundle(BundleFailure::UnsupportedFormat));
    }
    if !database.starts_with(SQLITE_MAGIC) {
        return Err(AppError::Bundle(BundleFailure::DatabaseImage));
    }
    let secrets = header
        .secrets
        .iter()
        .map(|entry| {
            Ok(MigrationSecret {
                name: CredentialName::new(&entry.name)?,
                secret: SecretValue::from_stored(&entry.secret)?,
            })
        })
        .collect::<Result<Vec<_>, AppError>>()?;
    Ok(MigrationPayload {
        secrets,
        database: database.to_vec(),
    })
}

/// The error of a payload that is not laid out as expected.
fn not_a_bundle_error() -> AppError {
    AppError::Bundle(BundleFailure::NotABundle)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Vec<u8> {
        let mut image = SQLITE_MAGIC.to_vec();
        image.extend_from_slice(&[7; 100]);
        image
    }

    fn sample() -> MigrationPayload {
        MigrationPayload {
            secrets: vec![MigrationSecret {
                name: CredentialName::new("box").unwrap(),
                secret: SecretValue::new("pa\"ss\\w\u{f1}").unwrap(),
            }],
            database: image(),
        }
    }

    /// A plaintext made by hand: length, JSON text, database bytes.
    fn raw(json: &str, database: &[u8]) -> Vec<u8> {
        let mut plain = u32::try_from(json.len()).unwrap().to_le_bytes().to_vec();
        plain.extend_from_slice(json.as_bytes());
        plain.extend_from_slice(database);
        plain
    }

    fn failure(plain: &[u8]) -> BundleFailure {
        match decode(plain).unwrap_err() {
            AppError::Bundle(failure) => failure,
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn a_payload_survives_the_round_trip() {
        let plain = encode(&sample()).unwrap();
        let back = decode(&plain).unwrap();
        assert_eq!(back.secrets, sample().secrets);
        assert_eq!(back.database, image());
    }

    #[test]
    fn a_secret_ending_in_a_line_break_keeps_it() {
        let payload = MigrationPayload {
            secrets: vec![MigrationSecret {
                name: CredentialName::new("box").unwrap(),
                secret: SecretValue::from_stored("key\r\n").unwrap(),
            }],
            database: image(),
        };
        let back = decode(&encode(&payload).unwrap()).unwrap();
        assert_eq!(back.secrets[0].secret.expose(), "key\r\n");
    }

    #[test]
    fn a_payload_without_secrets_round_trips() {
        let payload = MigrationPayload {
            secrets: Vec::new(),
            database: image(),
        };
        let back = decode(&encode(&payload).unwrap()).unwrap();
        assert_eq!(back.secrets, []);
    }

    #[test]
    fn structure_limits_are_enforced() {
        assert_eq!(failure(b"ab"), BundleFailure::NotABundle);
        let too_big = u32::try_from(MAX_HEADER_BYTES + 1).unwrap().to_le_bytes();
        assert_eq!(failure(&too_big), BundleFailure::NotABundle);
        assert_eq!(failure(&[10, 0, 0, 0, b'{']), BundleFailure::NotABundle);
        assert_eq!(
            failure(&raw("not json", &image())),
            BundleFailure::NotABundle
        );
        let extra = r#"{"format":1,"secrets":[],"more":1}"#;
        assert_eq!(failure(&raw(extra, &image())), BundleFailure::NotABundle);
    }

    #[test]
    fn format_and_database_are_checked() {
        let future = r#"{"format":2,"secrets":[]}"#;
        assert_eq!(
            failure(&raw(future, &image())),
            BundleFailure::UnsupportedFormat
        );
        let ok = r#"{"format":1,"secrets":[]}"#;
        assert_eq!(
            failure(&raw(ok, b"not a database")),
            BundleFailure::DatabaseImage
        );
        assert_eq!(failure(&raw(ok, b"")), BundleFailure::DatabaseImage);
    }

    #[test]
    fn names_and_secrets_go_through_the_domain() {
        let bad_name = r#"{"format":1,"secrets":[{"name":"Bad Name","secret":"x"}]}"#;
        assert!(matches!(
            decode(&raw(bad_name, &image())).unwrap_err(),
            AppError::Invalid(_)
        ));
        let empty = r#"{"format":1,"secrets":[{"name":"box","secret":""}]}"#;
        assert!(matches!(
            decode(&raw(empty, &image())).unwrap_err(),
            AppError::Invalid(_)
        ));
    }
}
