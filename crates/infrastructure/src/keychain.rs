//! Secrets in the operating system keychain: Keychain on macOS, Credential Manager on Windows,
//! Secret Service on Linux.

use keyring::{Entry, Error};
use rustymem_application::{AppError, SecretVault};
use rustymem_domain::{CredentialName, SecretValue};

use crate::entries::EntryStore;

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

    // Opens the entry of an account.
    fn entry(&self, account: &str) -> Result<Entry, AppError> {
        Entry::new(&self.service, account).map_err(failure)
    }
}

impl KeyringVault {
    // macOS may refuse a build the deletion of its own item ("Invalid attempt to change the
    // owner of this item"), while any program may delete one with the system tool.
    #[cfg(target_os = "macos")]
    fn delete_with_system_tool(&self, account: &str) -> Result<(), ()> {
        let deleted = std::process::Command::new("/usr/bin/security")
            .args([
                "delete-generic-password",
                "-s",
                &self.service,
                "-a",
                account,
            ])
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        if deleted { Ok(()) } else { Err(()) }
    }

    // Other systems have no such tool.
    #[cfg(not(target_os = "macos"))]
    #[allow(clippy::unused_self, reason = "same signature as the macOS version")]
    fn delete_with_system_tool(&self, _: &str) -> Result<(), ()> {
        Err(())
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

impl EntryStore for KeyringVault {
    // Stores the secret and reads it back, so a store that silently kept something else fails.
    fn put(&self, account: &str, secret: &SecretValue) -> Result<(), AppError> {
        self.entry(account)?
            .set_password(secret.expose())
            .map_err(failure)?;
        match self.get(account)? {
            Some(stored) if stored.expose() == secret.expose() => Ok(()),
            _ => Err(AppError::SecretStore {
                detail: "the secret store did not give back what was stored".to_owned(),
            }),
        }
    }

    fn get(&self, account: &str) -> Result<Option<SecretValue>, AppError> {
        match self.entry(account)?.get_password() {
            Ok(text) => Ok(Some(SecretValue::from_stored(&text)?)),
            Err(Error::NoEntry) => Ok(None),
            Err(error) => Err(failure(error)),
        }
    }

    fn remove(&self, account: &str) -> Result<(), AppError> {
        match self.entry(account)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(error) => self
                .delete_with_system_tool(account)
                .map_err(|()| failure(error)),
        }
    }
}

impl SecretVault for KeyringVault {
    fn store(&self, name: &CredentialName, secret: &SecretValue) -> Result<(), AppError> {
        self.put(name.as_str(), secret)
    }

    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        self.get(name.as_str())
    }

    fn delete(&self, name: &CredentialName) -> Result<(), AppError> {
        self.remove(name.as_str())
    }
}
