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
mod shared;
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
pub use shared::{MoveSharedSecrets, SecretNamespace};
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
    use crate::ports::{Clock, CredentialSecrets, SecretReader, TopicRepository, UnitOfWork};
    use crate::vault::fakes::Versions;
    use crate::vault::{SecretSlot, StagedSecret, VaultSummary};
    use crate::views::TopicSummary;

    /// Records each call in order, with the transaction boundaries.
    struct Store {
        credential: RefCell<Option<Credential>>,
        events: RefCell<Vec<&'static str>>,
        keychain_fails: bool,
        versions: Versions,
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
                versions: Versions::default(),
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

    impl SecretReader for Store {
        fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            self.versions.read(name)
        }
        fn current(&self, name: &CredentialName) -> Result<SecretSlot, AppError> {
            self.versions.current(name)
        }
    }

    impl CredentialSecrets for Store {
        fn reserve(&self, name: &CredentialName) -> Result<StagedSecret, AppError> {
            self.versions.reserve(name)
        }
        fn stage(
            &self,
            name: &CredentialName,
            secret: &SecretValue,
        ) -> Result<StagedSecret, AppError> {
            self.note("stage secret");
            self.versions.stage_fails.set(self.keychain_fails);
            self.versions.stage(name, secret)
        }
        fn adopt(&self, staged: &StagedSecret) -> Result<(), AppError> {
            self.note("adopt secret");
            self.versions.adopt(staged)
        }
        fn retire(&self, name: &CredentialName) -> Result<(), AppError> {
            self.note("retire secret");
            self.versions.retire(name)
        }
        fn discard(&self, staged: &StagedSecret) -> Result<(), AppError> {
            self.note("discard secret");
            self.versions.discard(staged)
        }
        fn settle(&self) -> Result<usize, AppError> {
            self.note("settle");
            self.versions.settle()
        }
        fn summary(&self) -> Result<VaultSummary, AppError> {
            self.versions.summary()
        }
        fn claim_here(&self) -> Result<(), AppError> {
            self.versions.claim_here()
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
            let before = (
                self.credential.borrow().clone(),
                self.versions.records.borrow().clone(),
            );
            let result = operation().and_then(|()| {
                if self.commit_fails.get() {
                    Err(AppError::Storage {
                        detail: "disk full".to_owned(),
                    })
                } else {
                    Ok(())
                }
            });
            if result.is_err() {
                *self.credential.borrow_mut() = before.0;
                *self.versions.records.borrow_mut() = before.1;
            }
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
    fn the_secret_is_staged_first_and_made_current_inside_the_transaction() {
        let store = Store::new(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        assert_eq!(
            store.events(),
            [
                "stage secret",
                "begin",
                "find",
                "upsert",
                "adopt secret",
                "commit",
                "settle"
            ]
        );
        assert_eq!(store.versions.secret_of("box").as_deref(), Some("p4ss"));
    }

    #[test]
    fn a_keychain_failure_writes_no_metadata() {
        let store = Store::new(true);
        let result = SaveCredential::new(&store, &store, &store, &store, &store).execute(&input());
        assert!(matches!(result, Err(AppError::SecretStore { .. })));
        assert_eq!(store.events(), ["stage secret"]);
        assert!(store.credential.borrow().is_none());
    }

    #[test]
    fn removal_retires_the_secret_then_deletes_the_row_and_cleans_up_after_the_commit() {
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
            [
                "begin",
                "find",
                "retire secret",
                "delete",
                "commit",
                "settle"
            ]
        );
        assert!(store.versions.entries.borrow().is_empty());
    }

    #[test]
    fn removing_a_row_without_a_secret_never_touches_the_keychain() {
        let store = Store::new(false);
        let mut no_secret = input();
        no_secret.secret = None;
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&no_secret)
            .unwrap();
        // Another database's secret under the same name, in the shared service of 0.8.
        store.versions.share("box", "theirs");
        store.events.borrow_mut().clear();
        RemoveCredential::new(&store, &store, &store)
            .execute("box")
            .unwrap();
        assert_eq!(
            store.events(),
            ["begin", "find", "delete", "commit", "settle"]
        );
        assert_eq!(store.versions.secret_of("box").as_deref(), Some("theirs"));
    }

    #[test]
    fn a_failed_commit_of_a_removal_keeps_the_secret_in_use() {
        let store = Store::new(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        store.commit_fails.set(true);
        let result = RemoveCredential::new(&store, &store, &store).execute("box");
        assert!(matches!(result, Err(AppError::Storage { .. })));
        assert_eq!(store.versions.secret_of("box").as_deref(), Some("p4ss"));
    }

    #[test]
    fn a_failed_commit_deletes_only_the_new_version_and_keeps_the_current_one() {
        let store = Store::new(false);
        store.commit_fails.set(true);
        let failed = SaveCredential::new(&store, &store, &store, &store, &store).execute(&input());
        assert!(failed.is_err());
        assert!(
            store.versions.entries.borrow().is_empty(),
            "the new entry is gone"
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
        assert_eq!(store.versions.secret_of("box").as_deref(), Some("p4ss"));
        assert_eq!(store.versions.entries.borrow().len(), 1);
    }

    #[test]
    fn a_rotation_by_another_command_survives_a_failed_commit() {
        let store = Store::new(false);
        SaveCredential::new(&store, &store, &store, &store, &store)
            .execute(&input())
            .unwrap();
        // Another command stores a newer secret while this save is failing to commit: the
        // failed save takes back only its own version, never the newer one.
        let name = CredentialName::new("box").unwrap();
        let theirs = store
            .versions
            .stage(&name, &SecretValue::new("theirs").unwrap())
            .unwrap();
        store.commit_fails.set(true);
        let mut mine = input();
        mine.secret = Some("mine".to_owned());
        assert!(
            SaveCredential::new(&store, &store, &store, &store, &store)
                .execute(&mine)
                .is_err()
        );
        store.versions.adopt(&theirs).unwrap();
        store.versions.settle().unwrap();
        assert_eq!(store.versions.secret_of("box").as_deref(), Some("theirs"));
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
