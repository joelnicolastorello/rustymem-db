//! Versioned entries over a real database and a keychain in memory: cuts between the keychain
//! and the commit, between the commit and the cleanup, two databases on one keychain, a copy
//! of the file, and the move of 82 secrets out of the shared service of 0.8.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use rustymem_application::{
    AppError, Clock, CredentialRepository, CredentialSecrets, MoveSharedSecrets, SecretReader,
    SecretSlot,
};
use rustymem_domain::{
    Binding, Credential, CredentialKind, CredentialName, SecretState, SecretValue, Timestamp,
    TopicName,
};

use super::*;
use crate::entries::{EntryStore, SHARED_SERVICE};
use crate::sqlite::{SqliteStore, create_at_schema};

/// Every service's entries, shared by the stores of one test, as one user's keychain is.
#[derive(Clone, Default)]
struct Keychain {
    entries: Rc<RefCell<BTreeMap<(String, String), String>>>,
    /// Writes fail after this many more succeed.
    writes_left: Rc<Cell<Option<u32>>>,
}

/// One service of the keychain.
struct Service {
    keychain: Keychain,
    service: String,
}

impl Keychain {
    fn service(&self, service: &str) -> Box<dyn EntryStore> {
        Box::new(Service {
            keychain: self.clone(),
            service: service.to_owned(),
        })
    }

    fn accounts(&self, service: &str) -> Vec<String> {
        self.entries
            .borrow()
            .keys()
            .filter(|(owner, _)| owner == service)
            .map(|(_, account)| account.clone())
            .collect()
    }

    fn services(&self) -> Vec<String> {
        let mut services: Vec<String> = self
            .entries
            .borrow()
            .keys()
            .map(|(service, _)| service.clone())
            .collect();
        services.dedup();
        services
    }
}

impl EntryStore for Service {
    fn put(&self, account: &str, secret: &SecretValue) -> Result<(), AppError> {
        if let Some(left) = self.keychain.writes_left.get() {
            if left == 0 {
                return Err(AppError::SecretStore {
                    detail: "locked".to_owned(),
                });
            }
            self.keychain.writes_left.set(Some(left - 1));
        }
        self.keychain.entries.borrow_mut().insert(
            (self.service.clone(), account.to_owned()),
            secret.expose().to_owned(),
        );
        Ok(())
    }
    fn get(&self, account: &str) -> Result<Option<SecretValue>, AppError> {
        let key = (self.service.clone(), account.to_owned());
        Ok(self
            .keychain
            .entries
            .borrow()
            .get(&key)
            .map(|text| SecretValue::from_stored(text).unwrap()))
    }
    fn remove(&self, account: &str) -> Result<(), AppError> {
        let key = (self.service.clone(), account.to_owned());
        self.keychain.entries.borrow_mut().remove(&key);
        Ok(())
    }
}

/// A clock the test moves.
struct Hands(Cell<i64>);

impl Clock for Hands {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_seconds(self.0.get())
    }
}

/// A database file in a folder of its own.
struct Place {
    dir: tempfile::TempDir,
}

impl Place {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }
    fn file(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }
}

// The versioned store of an open database.
fn vault<'a>(
    store: &'a SqliteStore,
    path: &Path,
    keychain: &Keychain,
    clock: &'a Hands,
) -> VersionedVault<'a> {
    let maker = |service: &str| keychain.service(service);
    VersionedVault::open(store, path, &maker, keychain.service(SHARED_SERVICE), clock).unwrap()
}

// A credential marked as having a secret.
fn stored(store: &SqliteStore, name: &str) -> CredentialName {
    use rustymem_application::TopicRepository;
    let topic = TopicName::new("work").unwrap();
    store
        .ensure(&topic, Timestamp::from_unix_seconds(1))
        .unwrap();
    let credential = Credential {
        name: CredentialName::new(name).unwrap(),
        topic,
        kind: CredentialKind::Other,
        host: None,
        port: None,
        username: None,
        note: None,
        secret: SecretState::Stored,
        binding: Binding::Open,
        host_keys: None,
        created: Timestamp::from_unix_seconds(1),
        updated: Timestamp::from_unix_seconds(1),
    };
    store.upsert(&credential).unwrap();
    credential.name
}

// Saves a secret as `cred add` does: staged, adopted in a transaction, settled.
fn save(store: &SqliteStore, vault: &VersionedVault<'_>, name: &CredentialName, secret: &str) {
    let staged = vault
        .stage(name, &SecretValue::new(secret).unwrap())
        .unwrap();
    store
        .atomically(|| {
            if vault.current(name)? != SecretSlot::Shared || vault.read(name)?.is_some() {
                vault.retire(name)?;
            }
            vault.adopt(&staged)
        })
        .unwrap();
    vault.settle().unwrap();
}

fn secret(vault: &VersionedVault<'_>, name: &CredentialName) -> Option<String> {
    vault
        .read(name)
        .unwrap()
        .map(|value| value.expose().to_owned())
}

#[test]
fn a_rotation_writes_a_new_entry_and_deletes_the_old_one_after_the_commit() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let store = SqliteStore::open(&place.file("a.db")).unwrap();
    let vault = vault(&store, &place.file("a.db"), &keychain, &clock);
    let name = stored(&store, "box");
    save(&store, &vault, &name, "one");
    save(&store, &vault, &name, "two");
    assert_eq!(secret(&vault, &name).as_deref(), Some("two"));
    let service = namespace_service(&vault.summary().unwrap().namespace);
    assert_eq!(keychain.accounts(&service), ["box#2"]);
    assert_eq!(vault.summary().unwrap().unsettled, 0);
}

#[test]
fn a_cut_between_the_keychain_and_the_commit_is_undone_at_the_next_start() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let path = place.file("a.db");
    let store = SqliteStore::open(&path).unwrap();
    let name = stored(&store, "box");
    {
        let vault = vault(&store, &path, &keychain, &clock);
        save(&store, &vault, &name, "kept");
        // The new entry is written, then the process dies before its transaction commits.
        vault
            .stage(&name, &SecretValue::new("lost").unwrap())
            .unwrap();
    }
    clock.0.set(100 + STALE_SECONDS + 1);
    let vault = vault(&store, &path, &keychain, &clock);
    let service = namespace_service(&vault.summary().unwrap().namespace);
    assert_eq!(keychain.accounts(&service).len(), 2);
    assert_eq!(vault.settle().unwrap(), 0);
    assert_eq!(keychain.accounts(&service), ["box#1"]);
    assert_eq!(secret(&vault, &name).as_deref(), Some("kept"));
    assert_eq!(vault.summary().unwrap().unsettled, 0);
}

#[test]
fn a_cut_between_the_commit_and_the_cleanup_is_finished_at_the_next_start() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let path = place.file("a.db");
    let store = SqliteStore::open(&path).unwrap();
    let name = stored(&store, "box");
    let first = vault(&store, &path, &keychain, &clock);
    save(&store, &first, &name, "old");
    let staged = first
        .stage(&name, &SecretValue::new("new").unwrap())
        .unwrap();
    store
        .atomically(|| {
            first.retire(&name)?;
            first.adopt(&staged)
        })
        .unwrap();
    drop(first);
    // Cut here: committed, the old entry not deleted yet.
    let vault = vault(&store, &path, &keychain, &clock);
    assert_eq!(secret(&vault, &name).as_deref(), Some("new"));
    assert_eq!(vault.summary().unwrap().unsettled, 1);
    vault.settle().unwrap();
    let service = namespace_service(&vault.summary().unwrap().namespace);
    assert_eq!(keychain.accounts(&service), ["box#2"]);
}

#[test]
fn a_failed_commit_takes_back_only_its_own_version() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let path = place.file("a.db");
    let store = SqliteStore::open(&path).unwrap();
    let name = stored(&store, "box");
    let vault = vault(&store, &path, &keychain, &clock);
    save(&store, &vault, &name, "old");
    let mine = vault
        .stage(&name, &SecretValue::new("mine").unwrap())
        .unwrap();
    let theirs = vault
        .stage(&name, &SecretValue::new("theirs").unwrap())
        .unwrap();
    let failed = store.atomically(|| {
        vault.retire(&name)?;
        vault.adopt(&mine)?;
        Err::<(), _>(AppError::Storage {
            detail: "disk full".to_owned(),
        })
    });
    assert!(failed.is_err());
    vault.discard(&mine).unwrap();
    // Another command commits its own version meanwhile; the failure above never touches it.
    store
        .atomically(|| {
            vault.retire(&name)?;
            vault.adopt(&theirs)
        })
        .unwrap();
    vault.settle().unwrap();
    assert_eq!(secret(&vault, &name).as_deref(), Some("theirs"));
    let service = namespace_service(&vault.summary().unwrap().namespace);
    assert_eq!(keychain.accounts(&service), ["box#3"]);
}

#[test]
fn a_version_collected_as_stale_cannot_be_adopted_late() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let path = place.file("a.db");
    let store = SqliteStore::open(&path).unwrap();
    let name = stored(&store, "box");
    let slow = vault(&store, &path, &keychain, &clock);
    let staged = slow
        .stage(&name, &SecretValue::new("late").unwrap())
        .unwrap();
    clock.0.set(100 + STALE_SECONDS + 1);
    vault(&store, &path, &keychain, &clock).settle().unwrap();
    let late = store.atomically(|| slow.adopt(&staged));
    assert!(matches!(late, Err(AppError::Conflict)));
    assert_eq!(slow.current(&name).unwrap(), SecretSlot::Shared);
}

#[test]
fn two_databases_keep_secrets_of_the_same_name_apart() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let (a_path, b_path) = (place.file("a.db"), place.file("b.db"));
    let (a, b) = (
        SqliteStore::open(&a_path).unwrap(),
        SqliteStore::open(&b_path).unwrap(),
    );
    let (a_vault, b_vault) = (
        vault(&a, &a_path, &keychain, &clock),
        vault(&b, &b_path, &keychain, &clock),
    );
    let (a_name, b_name) = (stored(&a, "box"), stored(&b, "box"));
    save(&a, &a_vault, &a_name, "from-a");
    save(&b, &b_vault, &b_name, "from-b");
    assert_eq!(secret(&a_vault, &a_name).as_deref(), Some("from-a"));
    assert_eq!(secret(&b_vault, &b_name).as_deref(), Some("from-b"));
    b.atomically(|| b_vault.retire(&b_name)).unwrap();
    b_vault.settle().unwrap();
    assert_eq!(secret(&a_vault, &a_name).as_deref(), Some("from-a"));
    assert_eq!(keychain.services().len(), 1, "b's entry is gone, a's stays");
}

#[test]
fn a_copy_of_the_file_elsewhere_reads_but_never_writes_or_cleans() {
    let (place, keychain, clock) = (Place::new(), Keychain::default(), Hands(Cell::new(100)));
    let path = place.file("a.db");
    let store = SqliteStore::open(&path).unwrap();
    let name = stored(&store, "box");
    let original = vault(&store, &path, &keychain, &clock);
    save(&store, &original, &name, "kept");
    original
        .stage(&name, &SecretValue::new("pending").unwrap())
        .unwrap();
    drop(original);
    drop(store);
    let copy_path = place.file("copy.db");
    std::fs::copy(&path, &copy_path).unwrap();
    let copy = SqliteStore::open(&copy_path).unwrap();
    clock.0.set(100 + STALE_SECONDS + 1);
    let copied = vault(&copy, &copy_path, &keychain, &clock);
    assert_eq!(secret(&copied, &name).as_deref(), Some("kept"));
    assert!(!copied.summary().unwrap().claimed_here);
    assert_eq!(copied.settle().unwrap(), 0);
    assert!(matches!(
        copied.stage(&name, &SecretValue::new("x").unwrap()),
        Err(AppError::ForeignCopy)
    ));
    assert!(matches!(
        copy.atomically(|| copied.retire(&name)),
        Err(AppError::ForeignCopy)
    ));
    let service = namespace_service(&copied.summary().unwrap().namespace);
    assert_eq!(
        keychain.accounts(&service).len(),
        2,
        "nothing of the original went"
    );
    copied.claim_here().unwrap();
    assert!(
        vault(&copy, &copy_path, &keychain, &clock)
            .summary()
            .unwrap()
            .claimed_here
    );
}

mod upgrade;
