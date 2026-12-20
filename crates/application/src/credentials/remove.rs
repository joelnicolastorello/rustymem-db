//! Use case: remove a credential and its secret.

use rustymem_domain::{CredentialName, SecretState, SecretValue};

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

    /// Removes an existing credential in one transaction. Only a secret this database marks as
    /// stored is deleted, so a row without one never touches a keychain entry of the same name
    /// that belongs to another database. The secret goes last; if the transaction still fails
    /// after it was deleted (the commit), it is stored back.
    pub fn execute(&self, name: &str) -> Result<(), AppError> {
        let name = CredentialName::new(name)?;
        let mut held: Option<SecretValue> = None;
        let removed = in_transaction(self.work, || {
            let credential = find_existing(self.credentials, &name)?;
            self.credentials.delete(&credential.name)?;
            if credential.secret == SecretState::Stored {
                held = self.secrets.read(&credential.name)?;
                self.secrets.delete(&credential.name)?;
            }
            Ok(())
        });
        match (removed, held) {
            (Err(error), Some(secret)) => Err(put_back(self.secrets, &name, &secret, error)),
            (result, _) => result,
        }
    }
}

/// Stores a secret again after the transaction that deleted it failed; the original error is
/// kept, with the second one when even that fails.
pub(super) fn put_back(
    secrets: &dyn SecretVault,
    name: &CredentialName,
    secret: &SecretValue,
    error: AppError,
) -> AppError {
    match secrets.store(name, secret) {
        Ok(()) => error,
        Err(again) => AppError::SecretStore {
            detail: format!("{error}; the secret could not be put back: {again}"),
        },
    }
}
