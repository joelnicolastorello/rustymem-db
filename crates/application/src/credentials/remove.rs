//! Use case: remove a credential and its secret.

use rustymem_domain::{CredentialName, SecretState};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{CredentialRepository, CredentialSecrets, UnitOfWork};
use crate::transaction::in_transaction;
use crate::vault::conclude;

/// Deletes the credential from the database and its secret from the keychain.
pub struct RemoveCredential<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn CredentialSecrets,
    work: &'a dyn UnitOfWork,
}

impl<'a> RemoveCredential<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn CredentialSecrets,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        Self {
            credentials,
            secrets,
            work,
        }
    }

    /// Removes an existing credential in one transaction, which marks its secret for deletion;
    /// the entry goes only after the commit, so a failed removal keeps the secret as it was. Only
    /// a secret this database marks as stored is touched.
    pub fn execute(&self, name: &str) -> Result<(), AppError> {
        let name = CredentialName::new(name)?;
        let removed = in_transaction(self.work, || {
            let credential = find_existing(self.credentials, &name)?;
            if credential.secret == SecretState::Stored {
                self.secrets.retire(&credential.name)?;
            }
            self.credentials.delete(&credential.name)
        });
        conclude(self.secrets, &[], removed)
    }
}
