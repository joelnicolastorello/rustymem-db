//! Use case: remove a credential and its secret.

use rustymem_domain::CredentialName;

use super::find_existing;
use crate::error::AppError;
use crate::ports::{CredentialRepository, SecretVault, UnitOfWork};
use crate::transaction::in_transaction;

/// Deletes the credential from the database and its secret from the keychain.
pub struct RemoveCredential<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
    work: &'a dyn UnitOfWork,
}

impl<'a> RemoveCredential<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        Self {
            credentials,
            secrets,
            work,
        }
    }

    /// Removes an existing credential in one transaction; the secret goes last, so a keychain
    /// failure keeps the credential.
    pub fn execute(&self, name: &str) -> Result<(), AppError> {
        let name = CredentialName::new(name)?;
        in_transaction(self.work, || {
            let credential = find_existing(self.credentials, &name)?;
            self.credentials.delete(&credential.name)?;
            self.secrets.delete(&credential.name)
        })
    }
}
