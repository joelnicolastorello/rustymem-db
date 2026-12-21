//! What crosses the boundary of the versioned secret store (decision 0029): each secret lives in
//! an entry of its own per version, and the database records which version is current.

use rustymem_domain::CredentialName;

use crate::error::AppError;
use crate::ports::CredentialSecrets;

/// Where a credential's current secret is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretSlot {
    /// No version recorded: the secret, if any, is still in the keychain service every
    /// database of rustymem 0.8 and older shared, under the credential's name.
    Shared,
    /// A versioned entry of this database's own namespace.
    Version {
        number: u64,
        /// The build that wrote the entry, when another build did (`cred handover`).
        holder: Option<BuildId>,
    },
}

/// A build of rustymem, by the SHA-256 of its binary, in lowercase hexadecimal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BuildId(String);

impl BuildId {
    /// Checks the form: 64 lowercase hexadecimal digits.
    pub fn new(hex: &str) -> Result<Self, AppError> {
        let sound = hex.len() == 64 && hex.bytes().all(is_lower_hex);
        if sound {
            Ok(Self(hex.to_owned()))
        } else {
            Err(AppError::Storage {
                detail: "a build id is not a SHA-256 in hexadecimal".to_owned(),
            })
        }
    }

    /// The hexadecimal text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// The keychain entry of one version: the database's namespace and the version number.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EntryAddress {
    pub namespace: String,
    pub version: u64,
}

impl EntryAddress {
    /// Checks an address given on the command line: a namespace of 32 lowercase hexadecimal
    /// digits and a version from 1.
    pub fn parse(namespace: &str, version: u64) -> Result<Self, AppError> {
        let sound = namespace.len() == 32 && namespace.bytes().all(is_lower_hex) && version > 0;
        if sound {
            Ok(Self {
                namespace: namespace.to_owned(),
                version,
            })
        } else {
            Err(AppError::SecretStore {
                detail: "not a keychain entry of rustymem".to_owned(),
            })
        }
    }
}

// One lowercase hexadecimal digit.
fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte)
}

/// A version written (or about to be written, for a handover) and recorded as pending; it
/// becomes current only through `adopt`, inside the transaction of the change.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StagedSecret {
    pub name: CredentialName,
    pub address: EntryAddress,
    /// The build that writes the entry, when it is not this one.
    pub holder: Option<BuildId>,
    /// Adopt only while this is still the current slot: for a copy of the current secret (a
    /// handover, a move out of the shared service), so a rotation meanwhile is never undone.
    pub replaces: Option<SecretSlot>,
}

/// The state of the versioned store, for `doctor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VaultSummary {
    pub namespace: String,
    /// Whether this database file is where its namespace was claimed; a copy elsewhere reads
    /// secrets but never writes or deletes an entry.
    pub claimed_here: bool,
    /// Stored secrets still in the shared service of rustymem 0.8 and older.
    pub shared: usize,
    /// Entries waiting to be deleted or finished after a cut.
    pub unsettled: usize,
}

/// Ends a change that may have staged secrets: when it failed, deletes the versions it staged
/// (never another command's); when it was committed, deletes what it replaced. A cleanup that
/// fails after a commit is left in the journal for the next run and shows in `doctor`, so it
/// never turns a committed change into an error.
pub(crate) fn conclude<T>(
    secrets: &dyn CredentialSecrets,
    staged: &[StagedSecret],
    result: Result<T, AppError>,
) -> Result<T, AppError> {
    match result {
        Ok(value) => {
            secrets.settle().ok();
            Ok(value)
        }
        Err(error) => {
            let left: Vec<&str> = staged
                .iter()
                .filter(|entry| secrets.discard(entry).is_err())
                .map(|entry| entry.name.as_str())
                .collect();
            if left.is_empty() {
                Err(error)
            } else {
                Err(AppError::SecretStore {
                    detail: format!(
                        "{error}; unused new entries left for the next run: {}",
                        left.join(", ")
                    ),
                })
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod fakes;
