//! Secrets in the operating system keychain: Keychain on macOS, Credential Manager on Windows,
//! Secret Service on Linux.

use keyring::{Entry, Error};
use rustymem_application::{AppError, SecretVault};
use rustymem_domain::{CredentialName, SecretValue};

/// Keychain entries under one service name, one per credential.
pub struct KeyringVault {
    service: String,
}

impl KeyringVault {
    /// Uses entries of the given service.
    #[must_use]
    pub fn new(service: &str) -> Self {
        Self {
            service: service.to_owned(),
        }
    }

    // Opens the entry of a credential.
    fn entry(&self, name: &CredentialName) -> Result<Entry, AppError> {
        Entry::new(&self.service, name.as_str()).map_err(failure)
    }
}

/// Converts a keychain error, without secret data.
#[allow(
    clippy::needless_pass_by_value,
    reason = "used directly as a map_err adapter"
)]
fn failure(error: Error) -> AppError {
    AppError::SecretStore {
        detail: error.to_string(),
    }
}

impl SecretVault for KeyringVault {
    // Stores the secret and reads it back, so a store that silently kept something else fails.
    fn store(&self, name: &CredentialName, secret: &SecretValue) -> Result<(), AppError> {
        self.entry(name)?
            .set_password(secret.expose())
            .map_err(failure)?;
        match self.read(name)? {
            Some(stored) if stored.expose() == secret.expose() => Ok(()),
            _ => Err(AppError::SecretStore {
                detail: "the secret store did not give back what was stored".to_owned(),
            }),
        }
    }

    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        match self.entry(name)?.get_password() {
            Ok(text) => Ok(Some(SecretValue::new(&text)?)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(failure(error)),
        }
    }

    fn delete(&self, name: &CredentialName) -> Result<(), AppError> {
        match self.entry(name)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => Err(failure(error)),
        }
    }
}
