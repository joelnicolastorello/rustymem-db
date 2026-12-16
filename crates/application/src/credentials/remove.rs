//! Use case: remove a credential and its secret.

use rustymem_domain::CredentialName;

use super::find_existing;
use crate::error::AppError;
use crate::ports::{CredentialRepository, SecretVault};

/// Deletes the secret from the keychain and the credential from the database.
pub struct RemoveCredential<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
}

impl<'a> RemoveCredential<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(credentials: &'a dyn CredentialRepository, secrets: &'a dyn SecretVault) -> Self {
        Self {
            credentials,
            secrets,
        }
    }

    /// Removes an existing credential.
    pub fn execute(&self, name: &str) -> Result<(), AppError> {
        let credential = find_existing(self.credentials, &CredentialName::new(name)?)?;
        self.secrets.delete(&credential.name)?;
        self.credentials.delete(&credential.name)
    }
}
