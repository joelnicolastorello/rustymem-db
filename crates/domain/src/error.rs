//! Validation errors of domain values.

use thiserror::Error;

/// Value whose validation failed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    MemoryName,
    TopicName,
    CredentialName,
    SessionId,
    Description,
    Body,
    MemoryKind,
    CredentialKind,
    Host,
    Port,
    Username,
    Secret,
    SearchText,
    ResultLimit,
    UnusedDays,
    SettingKey,
    SettingValue,
    BackupFile,
    EnvVarName,
    Program,
    Passphrase,
    SecretAction,
    SecretOutcome,
    HostKeys,
    HttpRequest,
}

/// Why a value was rejected.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    Empty,
    TooLong {
        max: usize,
    },
    TooMany {
        max: usize,
    },
    BadCharacter,
    MultiLine,
    OutOfRange {
        min: u32,
        max: u32,
    },
    NotAbsolute,
    Unknown,
    Mismatch,
    /// Another entry of the same input already uses this value.
    Duplicate,
}

/// A value that broke a domain rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("invalid {field:?}: {reason:?}")]
pub struct DomainError {
    pub field: Field,
    pub reason: Reason,
}

impl DomainError {
    /// Builds the error for a field and a reason.
    #[must_use]
    pub const fn new(field: Field, reason: Reason) -> Self {
        Self { field, reason }
    }
}

/// Parses a whole number inside a range, reporting the field on failure.
pub(crate) fn parse_in_range(
    raw: &str,
    field: Field,
    min: u32,
    max: u32,
) -> Result<u32, DomainError> {
    let number: u32 = raw
        .trim()
        .parse()
        .map_err(|_| DomainError::new(field, Reason::BadCharacter))?;
    if (min..=max).contains(&number) {
        Ok(number)
    } else {
        Err(DomainError::new(field, Reason::OutOfRange { min, max }))
    }
}
