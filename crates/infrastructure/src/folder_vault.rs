//! A stand-in keychain in a folder, only in development builds: the integration tests point
//! `RUSTYMEM_TEST_VAULT` at a throwaway folder so no test reaches the real keychain.

use std::path::PathBuf;

use rustymem_application::{AppError, SecretVault};
use rustymem_domain::{CredentialName, SecretValue};

use crate::entries::EntryStore;

/// One file per service and account in a folder.
pub struct FolderVault {
    dir: PathBuf,
    service: String,
}

impl FolderVault {
    /// Uses entries of `service` inside `dir`.
    #[must_use]
    pub fn new(dir: PathBuf, service: &str) -> Self {
        Self {
            dir,
            service: service.to_owned(),
        }
    }

    // The file of one entry; services and accounts are slugs, hexadecimal and `#`, so they are
    // safe file names.
    fn file(&self, account: &str) -> PathBuf {
        self.dir.join(format!("{}__{account}", self.service))
    }
}

/// Converts a file error.
fn failure(error: &std::io::Error) -> AppError {
    AppError::SecretStore {
        detail: error.to_string(),
    }
}

impl EntryStore for FolderVault {
    fn put(&self, account: &str, secret: &SecretValue) -> Result<(), AppError> {
        std::fs::create_dir_all(&self.dir).map_err(|error| failure(&error))?;
        std::fs::write(self.file(account), secret.expose()).map_err(|error| failure(&error))
    }

    fn get(&self, account: &str) -> Result<Option<SecretValue>, AppError> {
        match std::fs::read_to_string(self.file(account)) {
            Ok(text) => Ok(Some(SecretValue::from_stored(&text)?)),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(failure(&error)),
        }
    }

    fn remove(&self, account: &str) -> Result<(), AppError> {
        match std::fs::remove_file(self.file(account)) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(failure(&error)),
        }
    }
}

impl SecretVault for FolderVault {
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
