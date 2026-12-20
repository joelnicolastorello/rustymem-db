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
    /// The bundle's secrets and the credentials its database marks as stored do not match one
    /// to one (a name repeated, missing or extra).
    SecretsMismatch,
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
    #[error("secret not handed out: {0:?}")]
    NotApproved(Refusal),
    /// Credentials marked as having a secret whose secret the keychain did not give back;
    /// nothing was written as if it were complete.
    #[error("secrets missing from the secret store: {names:?}")]
    SecretsMissing { names: Vec<String> },
    /// Another command changed what this one decided on (a lost update was refused); running it
    /// again decides on the new state.
    #[error("changed by another command meanwhile")]
    Conflict,
    /// `cred handover` moved `moved` secrets and left these with this build; the seal stays.
    #[error("handover incomplete: {left:?} left with this build")]
    HandoverIncomplete { moved: usize, left: Vec<String> },
}

/// Why a secret was not handed out while approvals are on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// `cred exec` is off (`config set exec off`, the strict mode).
    ExecOff,
    /// The security state differs from its seal; secrets stay locked until the owner reseals.
    Tampered,
    /// The user said no, or the question timed out.
    Denied,
    /// There was no terminal and no dialog to ask with.
    NoPrompt,
    /// `cred show --reveal` whose output does not go to a terminal, where an assistant or another
    /// program would read it.
    NotTerminal,
    /// `cred exec` with a program that would print the secret or run code given on the command
    /// line (a shell, an interpreter or an environment printer).
    Program,
    /// `cred exec` with a bound credential, or a new host, port, user or kind for one: only
    /// `rustymem ssh` uses its secret, against the stored destination (decision 0022).
    Bound,
    /// `rustymem ssh` through the agent with a credential that is not bound: a sandboxed
    /// assistant could have pointed it at another host (decision 0023).
    Unbound,
}
