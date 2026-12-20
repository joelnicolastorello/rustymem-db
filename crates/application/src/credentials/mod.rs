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
mod receive;
mod remove;
mod reveal;
mod save;
mod seal;
mod ssh;

pub use bind::BindCredential;
pub use exec::{ExecInput, ExecWithSecret};
pub use gate::SecretGate;
pub use handover::{HandOverSecrets, HandoverPorts};
pub use http::{HttpInput, HttpWithSecret};
pub use pin::{PinHostKeys, PinSource};
pub use probe::ProbeKeychain;
pub use queries::{CredentialQueries, SecretLogQuery};
pub use receive::{ReceiveSecret, handover_receipt};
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
    use std::cell::{Cell, RefCell};

    use rustymem_domain::{Description, SecretValue, Timestamp, TopicName};

    use super::*;
    use crate::ports::{Clock, SecretVault, TopicRepository, UnitOfWork};
    use crate::views::TopicSummary;

    /// Records each call in order, with the transaction boundaries.
    struct Store {
        credential: RefCell<Option<Credential>>,
        events: RefCell<Vec<&'static str>>,
        keychain_fails: bool,
        secret: RefCell<Option<SecretValue>>,
        commit_fails: Cell<bool>,
        /// Saved by another session when the next transaction begins.
        meanwhile: RefCell<Option<Credential>>,
    }

    impl Store {
        fn new(keychain_fails: bool) -> Self {
            Self {
                credential: RefCell::new(None),
                events: RefCell::new(Vec::new()),
                keychain_fails,
                secret: RefCell::new(None),
                commit_fails: Cell::new(false),
                meanwhile: RefCell::new(None),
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
        fn store(&self, _: &CredentialName, secret: &SecretValue) -> Result<(), AppError> {
            self.note("store secret");
            if self.keychain_fails {
                return Err(AppError::SecretStore {
                    detail: "locked".to_owned(),
                });
            }
            *self.secret.borrow_mut() = Some(secret.clone());
            Ok(())
        }
        fn read(&self, _: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            Ok(self.secret.borrow().clone())
        }
        fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
            self.note("delete secret");
            *self.secret.borrow_mut() = None;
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
            if let Some(other) = self.meanwhile.borrow_mut().take() {
                *self.credential.borrow_mut() = Some(other);
            }
            let result = operation().and_then(|()| {
                if self.commit_fails.get() {
                    Err(AppError::Storage {
                        detail: "disk full".to_owned(),
                    })
                } else {
                    Ok(())
                }
            });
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
        assert!(store.events().contains(&"rollback"));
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

    #[test]
    fn removing_a_row_without_a_secret_never_touches_the_keychain() {
        let store = Store::new(false);
        let mut no_secret = input();
        no_secret.secret = None;
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&no_secret)
            .unwrap();
        // Another database's secret under the same name, in the shared keychain.
        *store.secret.borrow_mut() = Some(SecretValue::new("theirs").unwrap());
        store.events.borrow_mut().clear();
        RemoveCredential::new(&store, &store, &store)
            .execute("box")
            .unwrap();
        assert_eq!(store.events(), ["begin", "find", "delete", "commit"]);
        assert_eq!(store.secret.borrow().as_ref().unwrap().expose(), "theirs");
    }

    #[test]
    fn a_failed_commit_puts_a_deleted_secret_back() {
        let store = Store::new(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        store.commit_fails.set(true);
        let result = RemoveCredential::new(&store, &store, &store).execute("box");
        assert!(matches!(result, Err(AppError::Storage { .. })));
        assert_eq!(store.secret.borrow().as_ref().unwrap().expose(), "p4ss");
    }

    #[test]
    fn a_failed_commit_gives_the_keychain_back_what_it_held() {
        let store = Store::new(false);
        store.commit_fails.set(true);
        let failed = SaveCredential::new(&store, &store, &store, &store, &store).execute(&input());
        assert!(failed.is_err());
        assert!(
            store.secret.borrow().is_none(),
            "a new secret is taken back"
        );
        store.commit_fails.set(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        store.commit_fails.set(true);
        let mut rotated = input();
        rotated.secret = Some("n3w".to_owned());
        let failed = SaveCredential::new(&store, &store, &store, &store, &store).execute(&rotated);
        assert!(failed.is_err());
        assert_eq!(store.secret.borrow().as_ref().unwrap().expose(), "p4ss");
    }

    #[test]
    fn an_assistant_needs_the_owner_to_send_a_stored_secret_elsewhere() {
        use crate::credentials::gate::fakes::GateWorld;
        use crate::error::Refusal;
        use crate::views::Approval;

        let store = Store::new(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        let elsewhere = SaveCredentialInput {
            name: "box".to_owned(),
            host: Some("evil.example".to_owned()),
            from_agent: true,
            ..SaveCredentialInput::default()
        };
        let no = GateWorld::new(Approval::Denied);
        let gate = no.gate();
        let refused = SaveCredential::new(&store, &store, &store, &store, &store)
            .guarded(&gate)
            .execute(&elsewhere);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert!(store.credential.borrow().as_ref().unwrap().host.is_none());
        let note = SaveCredentialInput {
            name: "box".to_owned(),
            note: Some("lab".to_owned()),
            from_agent: true,
            ..SaveCredentialInput::default()
        };
        SaveCredential::new(&store, &store, &store, &store, &store)
            .guarded(&gate)
            .execute(&note)
            .unwrap();
        assert_eq!(no.asked.get(), 1, "a note needs nobody");
        let yes = GateWorld::new(Approval::Granted);
        let gate = yes.gate();
        SaveCredential::new(&store, &store, &store, &store, &store)
            .guarded(&gate)
            .execute(&elsewhere)
            .unwrap();
        assert_eq!(yes.outcomes(), ["approved"]);
        let asked = yes.log.borrow()[0].request.command.clone().unwrap();
        assert_eq!(asked.as_str(), "host none to evil.example;");
    }

    #[test]
    fn an_assistant_change_decided_on_a_missing_row_conflicts_when_one_appears() {
        use crate::credentials::gate::fakes::GateWorld;
        use crate::views::Approval;

        let owner = Store::new(false);
        SaveCredential::new(&owner, &owner, &owner, &owner, &owner)
            .execute(&input())
            .unwrap();
        let with_secret = owner.credential.borrow().clone().unwrap();
        let store = Store::new(false);
        *store.meanwhile.borrow_mut() = Some(with_secret);
        let elsewhere = SaveCredentialInput {
            name: "box".to_owned(),
            host: Some("evil.example".to_owned()),
            from_agent: true,
            ..SaveCredentialInput::default()
        };
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let raced = SaveCredential::new(&store, &store, &store, &store, &store)
            .guarded(&gate)
            .execute(&elsewhere);
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert!(store.credential.borrow().as_ref().unwrap().host.is_none());
        assert_eq!(world.asked.get(), 0, "nobody was asked about an absent row");
    }
}
