//! Credential use cases.

mod bind;
mod exec;
#[cfg(test)]
mod fakes;
pub(crate) mod gate;
mod handover;
mod http;
mod pin;
mod probe;
mod queries;
mod remove;
mod reveal;
mod save;
mod seal;
mod ssh;

pub use bind::BindCredential;
pub use exec::{ExecInput, ExecWithSecret};
pub use gate::SecretGate;
pub use handover::HandOverSecrets;
pub use http::{HttpInput, HttpWithSecret};
pub use pin::{PinHostKeys, PinSource};
pub use probe::ProbeKeychain;
pub use queries::{CredentialQueries, SecretLogQuery};
pub use remove::RemoveCredential;
pub use reveal::RevealSecret;
pub use save::{SaveCredential, SaveCredentialInput};
pub use seal::SealState;
pub use ssh::{SshInput, SshWithSecret};

use rustymem_domain::{Credential, CredentialName};

use crate::error::{AppError, Entity};
use crate::ports::CredentialRepository;

/// Loads a credential or fails with `NotFound`.
pub(crate) fn find_existing(
    credentials: &dyn CredentialRepository,
    name: &CredentialName,
) -> Result<Credential, AppError> {
    credentials.find(name)?.ok_or_else(|| AppError::NotFound {
        entity: Entity::Credential,
        name: name.as_str().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use rustymem_domain::{Description, SecretValue, Timestamp, TopicName};

    use super::*;
    use crate::ports::{Clock, SecretVault, TopicRepository, UnitOfWork};
    use crate::views::TopicSummary;

    /// Records each call in order, with the transaction boundaries.
    struct Store {
        credential: RefCell<Option<Credential>>,
        events: RefCell<Vec<&'static str>>,
        keychain_fails: bool,
    }

    impl Store {
        fn new(keychain_fails: bool) -> Self {
            Self {
                credential: RefCell::new(None),
                events: RefCell::new(Vec::new()),
                keychain_fails,
            }
        }

        fn note(&self, event: &'static str) {
            self.events.borrow_mut().push(event);
        }

        fn events(&self) -> Vec<&'static str> {
            self.events.borrow().clone()
        }
    }

    impl CredentialRepository for Store {
        fn find(&self, _: &CredentialName) -> Result<Option<Credential>, AppError> {
            self.note("find");
            Ok(self.credential.borrow().clone())
        }
        fn upsert(&self, credential: &Credential) -> Result<(), AppError> {
            self.note("upsert");
            *self.credential.borrow_mut() = Some(credential.clone());
            Ok(())
        }
        fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
            self.note("delete");
            Ok(())
        }
        fn list(&self, _: Option<&TopicName>) -> Result<Vec<Credential>, AppError> {
            Ok(Vec::new())
        }
    }

    impl SecretVault for Store {
        fn store(&self, _: &CredentialName, _: &SecretValue) -> Result<(), AppError> {
            self.note("store secret");
            if self.keychain_fails {
                return Err(AppError::SecretStore {
                    detail: "locked".to_owned(),
                });
            }
            Ok(())
        }
        fn read(&self, _: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            Ok(None)
        }
        fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
            self.note("delete secret");
            Ok(())
        }
    }

    impl TopicRepository for Store {
        fn ensure(&self, _: &TopicName, _: Timestamp) -> Result<(), AppError> {
            Ok(())
        }
        fn describe(&self, _: &TopicName, _: &Description, _: Timestamp) -> Result<(), AppError> {
            Ok(())
        }
        fn list(&self) -> Result<Vec<TopicSummary>, AppError> {
            Ok(Vec::new())
        }
    }

    impl UnitOfWork for Store {
        fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
            self.note("begin");
            let result = operation();
            self.note(if result.is_ok() { "commit" } else { "rollback" });
            result
        }
    }

    impl Clock for Store {
        fn now(&self) -> Timestamp {
            Timestamp::from_unix_seconds(1)
        }
    }

    fn input() -> SaveCredentialInput {
        SaveCredentialInput {
            name: "box".to_owned(),
            secret: Some("p4ss\n".to_owned()),
            ..SaveCredentialInput::default()
        }
    }

    #[test]
    fn the_secret_is_stored_last_inside_the_transaction() {
        let store = Store::new(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        assert_eq!(
            store.events(),
            ["begin", "find", "upsert", "store secret", "commit"]
        );
    }

    #[test]
    fn a_keychain_failure_rolls_the_metadata_back() {
        let store = Store::new(true);
        let result = SaveCredential::new(&store, &store, &store, &store, &store).execute(&input());
        assert!(matches!(result, Err(AppError::SecretStore { .. })));
        assert_eq!(store.events().last(), Some(&"rollback"));
    }

    #[test]
    fn removal_deletes_the_row_then_the_secret_in_one_transaction() {
        let store = Store::new(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        store.events.borrow_mut().clear();
        RemoveCredential::new(&store, &store, &store)
            .execute("box")
            .unwrap();
        assert_eq!(
            store.events(),
            ["begin", "find", "delete", "delete secret", "commit"]
        );
    }
}
