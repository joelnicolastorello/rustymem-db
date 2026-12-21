//! Use case: move the secrets a database still keeps in the keychain service that every
//! database of rustymem 0.8 and older shared into versioned entries of its own (decision 0029).

use rustymem_domain::{CredentialName, SecretState};

use crate::error::AppError;
use crate::ports::{CredentialRepository, CredentialSecrets, UnitOfWork};
use crate::transaction::in_transaction;
use crate::vault::{SecretSlot, VaultSummary, conclude};
use crate::views::HandedOver;

/// This database's keychain namespace: its state for `doctor`, and `cred claim`.
pub struct SecretNamespace<'a> {
    secrets: &'a dyn CredentialSecrets,
}

impl<'a> SecretNamespace<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(secrets: &'a dyn CredentialSecrets) -> Self {
        Self { secrets }
    }

    /// The namespace and what is left to move or clean.
    pub fn summary(&self) -> Result<VaultSummary, AppError> {
        self.secrets.summary()
    }

    /// Records this file as where the namespace lives.
    pub fn claim(&self) -> Result<VaultSummary, AppError> {
        self.secrets.claim_here()?;
        self.secrets.summary()
    }
}

/// Copies each shared secret into a new version of this database's namespace, makes it current
/// and only then deletes the shared entry; a run cut short is resumed by the next one.
pub struct MoveSharedSecrets<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn CredentialSecrets,
    work: &'a dyn UnitOfWork,
}

impl<'a> MoveSharedSecrets<'a> {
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

    /// Moves every stored secret still in the shared service. A secret the shared service does
    /// not have, or one that changed meanwhile, stays where it is and makes the move fail with
    /// `HandoverIncomplete` naming it; what moved stays moved.
    pub fn execute(&self) -> Result<HandedOver, AppError> {
        let mut outcome = HandedOver::default();
        let mut left = Vec::new();
        for credential in self.credentials.list(None)? {
            if credential.secret != SecretState::Stored
                || self.secrets.current(&credential.name)? != SecretSlot::Shared
            {
                continue;
            }
            if self.move_one(&credential.name) {
                outcome.moved.push(credential.name);
            } else {
                left.push(credential.name.as_str().to_owned());
            }
        }
        if left.is_empty() {
            Ok(outcome)
        } else {
            Err(AppError::HandoverIncomplete {
                moved: outcome.moved.len(),
                left,
            })
        }
    }

    // Reads the shared secret under the write lock, writes it to a new version read back by the
    // store, and adopts that version only while the credential still uses the shared entry.
    fn move_one(&self, name: &CredentialName) -> bool {
        let read = in_transaction(self.work, || {
            if self.secrets.current(name)? == SecretSlot::Shared {
                self.secrets.read(name)
            } else {
                Ok(None)
            }
        });
        let Ok(Some(secret)) = read else {
            return false;
        };
        let Ok(mut staged) = self.secrets.stage(name, &secret) else {
            return false;
        };
        staged.replaces = Some(SecretSlot::Shared);
        let adopted = in_transaction(self.work, || self.secrets.adopt(&staged));
        conclude(self.secrets, std::slice::from_ref(&staged), adopted).is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fakes::Shelf;
    use crate::ports::SecretReader;
    use crate::vault::fakes::Versions;

    #[test]
    fn a_shared_secret_moves_to_a_version_and_the_shared_entry_goes() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let secrets = Versions::default();
        secrets.share("box", "p4ss");
        let done = MoveSharedSecrets::new(&shelf, &secrets, &shelf)
            .execute()
            .unwrap();
        assert_eq!(done.moved.len(), 1);
        assert_eq!(secrets.secret_of("box").as_deref(), Some("p4ss"));
        assert!(secrets.shared.borrow().is_empty());
        let box_name = CredentialName::new("box").unwrap();
        assert!(matches!(
            secrets.current(&box_name).unwrap(),
            SecretSlot::Version { .. }
        ));
        let again = MoveSharedSecrets::new(&shelf, &secrets, &shelf)
            .execute()
            .unwrap();
        assert!(
            again.moved.is_empty(),
            "a second run has nothing left to move"
        );
    }

    #[test]
    fn a_secret_missing_from_the_shared_service_is_left_and_named() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let secrets = Versions::default();
        let failed = MoveSharedSecrets::new(&shelf, &secrets, &shelf).execute();
        assert!(matches!(
            failed,
            Err(AppError::HandoverIncomplete { moved: 0, ref left }) if left == &["box"]
        ));
    }

    #[test]
    fn a_store_that_fails_keeps_the_shared_entry() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let secrets = Versions::default();
        secrets.share("box", "p4ss");
        secrets.stage_fails.set(true);
        assert!(
            MoveSharedSecrets::new(&shelf, &secrets, &shelf)
                .execute()
                .is_err()
        );
        assert_eq!(secrets.secret_of("box").as_deref(), Some("p4ss"));
        assert!(secrets.records.borrow().pending.is_empty());
    }
}
