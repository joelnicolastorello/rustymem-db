//! Tests of `cred handover` with a stand-in new build, keychain and seal.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::Path;

use rustymem_domain::{CredentialName, SecretValue};

use super::{HandOverSecrets, HandoverPorts};
use crate::credentials::fakes::Shelf;
use crate::credentials::gate::fakes::GateWorld;
use crate::error::{AppError, Refusal};
use crate::ports::{SecretReceiver, SecretVault};
use crate::views::{Approval, HandedOver, Integrity};

/// A new build that takes secrets, or refuses all of them.
struct NewBuild {
    works: bool,
    got: RefCell<Vec<String>>,
}

impl SecretReceiver for NewBuild {
    fn receive(&self, _: &Path, name: &CredentialName, _: &SecretValue) -> Result<(), AppError> {
        self.got.borrow_mut().push(name.as_str().to_owned());
        if self.works {
            Ok(())
        } else {
            Err(AppError::SecretStore {
                detail: "no".to_owned(),
            })
        }
    }
}

fn build(works: bool) -> NewBuild {
    NewBuild {
        works,
        got: RefCell::new(Vec::new()),
    }
}

/// A keychain in memory; `lost` drops every write, as a keychain that lost an item.
#[derive(Default)]
struct Vault {
    kept: RefCell<BTreeMap<String, SecretValue>>,
}

impl Vault {
    fn holding(name: &str, secret: &str) -> Self {
        let vault = Self::default();
        vault
            .store(
                &CredentialName::new(name).unwrap(),
                &SecretValue::new(secret).unwrap(),
            )
            .unwrap();
        vault
    }

    fn has(&self, name: &str) -> bool {
        self.kept.borrow().contains_key(name)
    }
}

impl SecretVault for Vault {
    fn store(&self, name: &CredentialName, secret: &SecretValue) -> Result<(), AppError> {
        self.kept
            .borrow_mut()
            .insert(name.as_str().to_owned(), secret.clone());
        Ok(())
    }
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        Ok(self.kept.borrow().get(name.as_str()).cloned())
    }
    fn delete(&self, name: &CredentialName) -> Result<(), AppError> {
        self.kept.borrow_mut().remove(name.as_str());
        Ok(())
    }
}

// Runs a handover of `names` over the shelf's credential `box`.
fn hand_over(
    shelf: &Shelf,
    (secrets, hold): (&Vault, &Vault),
    target: &NewBuild,
    gates: &GateWorld,
    names: &[String],
) -> Result<HandedOver, AppError> {
    let gate = gates.gate();
    let ports = HandoverPorts {
        credentials: shelf,
        secrets,
        hold,
        receiver: target,
        integrity: gates,
    };
    HandOverSecrets::new(ports, &gate).execute(Path::new("/new/rustymem"), names)
}

#[test]
fn one_approval_moves_every_stored_secret_and_releases_the_seal() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let (secrets, hold) = (Vault::holding("box", "p4ss"), Vault::default());
    let gates = GateWorld::new(Approval::Granted);
    let target = build(true);
    let done = hand_over(&shelf, (&secrets, &hold), &target, &gates, &[]).unwrap();
    assert_eq!((done.moved.len(), done.released), (1, true));
    assert_eq!(gates.outcomes(), ["approved"]);
    assert_eq!(gates.seal.get(), Integrity::Unsealed);
    assert!(!hold.has("box"), "the copy goes once the new build has it");
}

#[test]
fn a_refused_handover_gives_nothing() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let (secrets, hold) = (Vault::holding("box", "p4ss"), Vault::default());
    let gates = GateWorld::new(Approval::Denied);
    let target = build(true);
    let refused = hand_over(&shelf, (&secrets, &hold), &target, &gates, &[]);
    assert!(matches!(
        refused,
        Err(AppError::NotApproved(Refusal::Denied))
    ));
    assert!(target.got.borrow().is_empty());
    assert_eq!(gates.seal.get(), Integrity::Intact);
}

#[test]
fn a_secret_the_new_build_cannot_take_stays_here_and_keeps_the_seal() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let (secrets, hold) = (Vault::holding("box", "p4ss"), Vault::default());
    let gates = GateWorld::new(Approval::Granted);
    let target = build(false);
    let failed = hand_over(&shelf, (&secrets, &hold), &target, &gates, &[]);
    assert!(matches!(
        failed,
        Err(AppError::HandoverIncomplete { moved: 0, ref left }) if left == &["box"]
    ));
    assert!(secrets.has("box"));
    assert!(!hold.has("box"));
    assert_eq!(gates.seal.get(), Integrity::Intact);
    let other = hand_over(
        &shelf,
        (&secrets, &hold),
        &target,
        &gates,
        &["other".to_owned()],
    );
    assert_eq!(other.unwrap(), HandedOver::default());
}

#[test]
fn a_stored_secret_missing_from_the_keychain_is_reported_and_keeps_the_seal() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let (secrets, hold) = (Vault::default(), Vault::default());
    let gates = GateWorld::new(Approval::Granted);
    let target = build(true);
    let failed = hand_over(&shelf, (&secrets, &hold), &target, &gates, &[]);
    assert!(matches!(
        failed,
        Err(AppError::HandoverIncomplete { ref left, .. }) if left == &["box"]
    ));
    assert_eq!(gates.seal.get(), Integrity::Intact);
}

#[test]
fn releasing_a_seal_asks_even_without_secrets() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    shelf.forget_secret();
    let (secrets, hold) = (Vault::default(), Vault::default());
    let gates = GateWorld::new(Approval::Denied);
    let target = build(true);
    let refused = hand_over(&shelf, (&secrets, &hold), &target, &gates, &[]);
    assert!(matches!(refused, Err(AppError::NotApproved(_))));
    assert_eq!(gates.seal.get(), Integrity::Intact);
    gates.seal.set(Integrity::Unsealed);
    let nothing = hand_over(&shelf, (&secrets, &hold), &target, &gates, &[]).unwrap();
    assert_eq!(nothing, HandedOver::default());
    assert_eq!(gates.asked.get(), 1);
}

#[test]
fn a_copy_left_by_a_handover_cut_short_is_put_back() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    // Cut after our item was deleted and before the new build answered.
    let (secrets, hold) = (Vault::default(), Vault::holding("box", "p4ss"));
    let gates = GateWorld::new(Approval::Granted);
    let target = build(true);
    let done = hand_over(
        &shelf,
        (&secrets, &hold),
        &target,
        &gates,
        &["box".to_owned()],
    )
    .unwrap();
    assert_eq!(done.moved.len(), 1);
    assert!(!hold.has("box"));
}
