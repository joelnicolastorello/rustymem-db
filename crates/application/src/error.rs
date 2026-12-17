//! Errors of the use cases.

use rustymem_domain::DomainError;
use thiserror::Error;

/// Kind of stored record an error refers to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Entity {
    Memory,
    Topic,
    Credential,
    Secret,
    Folder,
    File,
    Database,
}

/// Why a migration bundle could not be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BundleFailure {
    NotABundle,
    UnsupportedFormat,
    /// A wrong passphrase and a damaged file look the same on purpose.
    WrongPassphraseOrDamaged,
    DatabaseImage,
}

/// Expected failures of the use cases; each variant is an error code.
#[derive(Debug, Error)]
pub enum AppError {
    #[error(transparent)]
    Invalid(#[from] DomainError),
    #[error("{entity:?} not found: {name}")]
    NotFound { entity: Entity, name: String },
    #[error("{entity:?} already exists: {name}")]
    AlreadyExists { entity: Entity, name: String },
    #[error("secret store failure: {detail}")]
    SecretStore { detail: String },
    #[error("storage failure: {detail}")]
    Storage { detail: String },
    #[error("file failure: {detail}")]
    Files { detail: String },
    #[error("cannot run {program}: {detail}")]
    Program { program: String, detail: String },
    #[error("migration bundle failure: {0:?}")]
    Bundle(BundleFailure),
}
