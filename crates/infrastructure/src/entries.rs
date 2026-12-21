//! Raw entries of one keychain service, addressed by account: what the versioned secret store
//! and the receiving side of a handover are built on (decision 0029).

use rustymem_application::AppError;
use rustymem_domain::SecretValue;

/// The entries of one service in the system keychain (or in its stand-in folder).
pub trait EntryStore {
    /// Saves or replaces an entry and reads it back.
    fn put(&self, account: &str, secret: &SecretValue) -> Result<(), AppError>;
    /// Reads an entry; `None` when there is none.
    fn get(&self, account: &str) -> Result<Option<SecretValue>, AppError>;
    /// Deletes an entry; a missing one is not an error.
    fn remove(&self, account: &str) -> Result<(), AppError>;
}

/// The keychain service every database of rustymem 0.8 and older shared, with the credential's
/// name as the account.
pub const SHARED_SERVICE: &str = "rustymem-db";

/// The keychain service of one database's namespace.
#[must_use]
pub fn namespace_service(namespace: &str) -> String {
    format!("{SHARED_SERVICE}.{namespace}")
}

/// The account of one version of a credential's secret; `#` never appears in a name.
#[must_use]
pub fn version_account(name: &str, version: u64) -> String {
    format!("{name}#{version}")
}
