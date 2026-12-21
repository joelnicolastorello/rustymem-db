//! Tests of `cred handover` with a stand-in new build, versioned keychain and seal.

use std::cell::{Cell, RefCell};
use std::path::Path;

use rustymem_domain::{CredentialName, SecretValue};

use super::{HandOverSecrets, HandoverPorts};
use crate::credentials::fakes::Shelf;
use crate::credentials::gate::fakes::GateWorld;
use crate::error::{AppError, Refusal};
use crate::ports::{CredentialSecrets, SecretReader, SecretReceiver};
use crate::vault::fakes::Versions;
use crate::vault::{BuildId, EntryAddress, SecretSlot};
use crate::views::{Approval, HandedOver, Integrity};

/// A new build that writes the reserved entries it is given, or refuses all of them; it may
/// also rotate the secret meanwhile, as another command would.
struct NewBuild<'v> {
    works: bool,
    versions: &'v Versions,
    got: RefCell<Vec<String>>,
    rotate_first: Cell<bool>,
}

impl SecretReceiver for NewBuild<'_> {
    fn identify(&self, _: &Path) -> Result<BuildId, AppError> {
        Ok(new_build())
    }

    fn receive(
        &self,
        _: &Path,
        name: &CredentialName,
        at: Option<&EntryAddress>,
        secret: &SecretValue,
    ) -> Result<(), AppError> {
        self.got.borrow_mut().push(name.as_str().to_owned());
        if self.rotate_first.replace(false) {
            let rotated = self.versions.stage(name, &SecretValue::new("n3w")?)?;
            self.versions.adopt(&rotated)?;
        }
        if !self.works {
            return Err(AppError::SecretStore {
                detail: "no".to_owned(),
            });
        }
        match at {
            Some(at) => {
                self.versions
                    .entries
                    .borrow_mut()
                    .insert(at.version, secret.clone());
            }
            None => self.versions.share(name.as_str(), secret.expose()),
        }
        Ok(())
    }
}

fn new_build() -> BuildId {
    BuildId::new(&"ab".repeat(32)).unwrap()
}

fn build(works: bool, versions: &Versions) -> NewBuild<'_> {
    NewBuild {
        works,
        versions,
        got: RefCell::new(Vec::new()),
        rotate_first: Cell::new(false),
    }
}

/// The credential `box` with `p4ss` in the shared service of 0.8.
fn shared_box() -> Versions {
    let versions = Versions::default();
    versions.share("box", "p4ss");
    versions
}

// Runs a handover of `names` over the shelf's credential `box`.
fn hand_over(
    shelf: &Shelf,
    secrets: &Versions,
    target: &NewBuild<'_>,
    gates: &GateWorld,
    names: &[String],
) -> Result<HandedOver, AppError> {
    let gate = gates.gate();
    let ports = HandoverPorts {
        credentials: shelf,
        secrets,
        receiver: target,
        integrity: gates,
        work: gates,
    };
    HandOverSecrets::new(ports, &gate).execute(Path::new("/new/rustymem"), names)
}

// Gives every secret back to an older build, in the shared service.
fn hand_back(
    shelf: &Shelf,
    secrets: &Versions,
    target: &NewBuild<'_>,
    gates: &GateWorld,
) -> Result<HandedOver, AppError> {
    let gate = gates.gate();
    let ports = HandoverPorts {
        credentials: shelf,
        secrets,
        receiver: target,
        integrity: gates,
        work: gates,
    };
    HandOverSecrets::new(ports, &gate).back_to_shared(Path::new("/old/rustymem"), &[])
}

// The holder of the current version of `box`.
fn holder(versions: &Versions) -> Option<BuildId> {
    match versions
        .current(&CredentialName::new("box").unwrap())
        .unwrap()
    {
        SecretSlot::Version { holder, .. } => holder,
        SecretSlot::Shared => None,
    }
}

#[test]
fn one_approval_moves_every_stored_secret_and_releases_the_seal() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let secrets = shared_box();
    let gates = GateWorld::new(Approval::Granted);
    let target = build(true, &secrets);
    let done = hand_over(&shelf, &secrets, &target, &gates, &[]).unwrap();
    assert_eq!((done.moved.len(), done.released), (1, true));
    assert_eq!(gates.outcomes(), ["approved"]);
    assert_eq!(gates.seal.get(), Integrity::Unsealed);
    assert_eq!(holder(&secrets), Some(new_build()));
    assert_eq!(secrets.secret_of("box").as_deref(), Some("p4ss"));
    assert!(
        secrets.shared.borrow().is_empty(),
        "the old entry goes after the commit"
    );
}

#[test]
fn a_refused_handover_gives_nothing() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let secrets = shared_box();
    let gates = GateWorld::new(Approval::Denied);
    let target = build(true, &secrets);
    let refused = hand_over(&shelf, &secrets, &target, &gates, &[]);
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
    let secrets = shared_box();
    let gates = GateWorld::new(Approval::Granted);
    let target = build(false, &secrets);
    let failed = hand_over(&shelf, &secrets, &target, &gates, &[]);
    assert!(matches!(
        failed,
        Err(AppError::HandoverIncomplete { moved: 0, ref left }) if left == &["box"]
    ));
    assert_eq!(secrets.secret_of("box").as_deref(), Some("p4ss"));
    assert!(
        secrets.records.borrow().pending.is_empty(),
        "the reserved version is dropped"
    );
    assert_eq!(gates.seal.get(), Integrity::Intact);
    let other = hand_over(&shelf, &secrets, &target, &gates, &["other".to_owned()]);
    assert_eq!(other.unwrap(), HandedOver::default());
}

#[test]
fn a_stored_secret_missing_from_the_keychain_is_reported_and_keeps_the_seal() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let secrets = Versions::default();
    let gates = GateWorld::new(Approval::Granted);
    let target = build(true, &secrets);
    let failed = hand_over(&shelf, &secrets, &target, &gates, &[]);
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
    let secrets = Versions::default();
    let gates = GateWorld::new(Approval::Denied);
    let target = build(true, &secrets);
    let refused = hand_over(&shelf, &secrets, &target, &gates, &[]);
    assert!(matches!(refused, Err(AppError::NotApproved(_))));
    assert_eq!(gates.seal.get(), Integrity::Intact);
    gates.seal.set(Integrity::Unsealed);
    let nothing = hand_over(&shelf, &secrets, &target, &gates, &[]).unwrap();
    assert_eq!(nothing, HandedOver::default());
    assert_eq!(gates.asked.get(), 1);
}

#[test]
fn a_second_run_skips_what_the_new_build_holds_and_then_releases_the_seal() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let secrets = shared_box();
    let gates = GateWorld::new(Approval::Granted);
    let first = build(true, &secrets);
    hand_over(&shelf, &secrets, &first, &gates, &["box".to_owned()]).unwrap();
    assert_eq!(
        gates.seal.get(),
        Integrity::Intact,
        "a partial run keeps the seal"
    );
    let again = build(true, &secrets);
    let done = hand_over(&shelf, &secrets, &again, &gates, &[]).unwrap();
    assert!(again.got.borrow().is_empty(), "nothing is given twice");
    assert_eq!((done.moved.len(), done.released), (0, true));
}

#[test]
fn a_rotation_while_the_new_build_writes_is_kept_and_reported() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let secrets = shared_box();
    let gates = GateWorld::new(Approval::Granted);
    let target = build(true, &secrets);
    target.rotate_first.set(true);
    let failed = hand_over(&shelf, &secrets, &target, &gates, &[]);
    assert!(matches!(failed, Err(AppError::HandoverIncomplete { .. })));
    assert_eq!(secrets.secret_of("box").as_deref(), Some("n3w"));
    assert_eq!(gates.seal.get(), Integrity::Intact);
}

#[test]
fn going_back_puts_every_secret_in_the_shared_service_and_drops_the_version() {
    let shelf = Shelf::with_host(Some("10.0.0.5"));
    let secrets = shared_box();
    let gates = GateWorld::new(Approval::Granted);
    hand_over(
        &shelf,
        &secrets,
        &build(true, &secrets),
        &gates,
        &["box".to_owned()],
    )
    .unwrap();
    let old = build(true, &secrets);
    let done = hand_back(&shelf, &secrets, &old, &gates).unwrap();
    assert_eq!((done.moved.len(), done.released), (1, true));
    let name = CredentialName::new("box").unwrap();
    assert_eq!(secrets.current(&name).unwrap(), SecretSlot::Shared);
    assert_eq!(secrets.secret_of("box").as_deref(), Some("p4ss"));
    assert!(
        secrets.entries.borrow().is_empty(),
        "the version goes after the commit"
    );
}
