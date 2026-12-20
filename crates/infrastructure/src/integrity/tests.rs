//! The seal over writes through the keeper, with a stand-in keychain in a folder.

use rustymem_application::{CredentialRepository, Integrity, IntegrityGuard};
use rustymem_domain::{
    Binding, Credential, CredentialKind, CredentialName, Host, SecretState, Timestamp, TopicName,
};

use super::SealKeeper;
use crate::FolderVault;
use crate::sqlite::SqliteStore;

// A credential with a host, in the topic `work`.
fn credential(host: &str) -> Credential {
    Credential {
        name: CredentialName::new("box").unwrap(),
        topic: TopicName::new("work").unwrap(),
        kind: CredentialKind::Ssh,
        host: Some(Host::new(host).unwrap()),
        port: None,
        username: None,
        note: None,
        secret: SecretState::Absent,
        binding: Binding::Open,
        host_keys: None,
        created: Timestamp::from_unix_seconds(1),
        updated: Timestamp::from_unix_seconds(1),
    }
}

// A sealed database with the topic `work`, and its keeper.
fn sealed(dir: &std::path::Path) -> (SqliteStore, std::path::PathBuf) {
    let path = dir.join("memory.db");
    let store = SqliteStore::open(&path).unwrap();
    store
        .connection
        .execute_batch("INSERT INTO topics (name, created_at, updated_at) VALUES ('work', 1, 1);")
        .unwrap();
    (store, path)
}

fn keeper<'a>(store: &'a SqliteStore, path: &std::path::Path) -> SealKeeper<'a> {
    let vault = FolderVault::new(path.with_extension("vault"), "seal");
    SealKeeper::new(store, path, Box::new(vault)).unwrap()
}

#[test]
fn a_change_through_the_keeper_is_sealed_as_it_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let (store, path) = sealed(dir.path());
    keeper(&store, &path).reseal().unwrap();
    keeper(&store, &path)
        .upsert(&credential("10.0.0.5"))
        .unwrap();
    assert_eq!(
        keeper(&store, &path).integrity().unwrap(),
        Integrity::Intact
    );
}

#[test]
fn a_seal_that_cannot_be_written_undoes_the_change_and_says_so() {
    let dir = tempfile::tempdir().unwrap();
    let (store, path) = sealed(dir.path());
    keeper(&store, &path).reseal().unwrap();
    store
        .connection
        .execute_batch(
            "CREATE TRIGGER locked BEFORE UPDATE ON integrity
             BEGIN SELECT RAISE(ABORT, 'locked'); END;",
        )
        .unwrap();
    let failed = keeper(&store, &path).upsert(&credential("10.0.0.5"));
    assert!(failed.is_err());
    assert!(
        store
            .find(&CredentialName::new("box").unwrap())
            .unwrap()
            .is_none()
    );
}

#[test]
fn a_change_made_while_the_seal_was_broken_stays_broken() {
    let dir = tempfile::tempdir().unwrap();
    let (store, path) = sealed(dir.path());
    keeper(&store, &path).reseal().unwrap();
    store
        .connection
        .execute_batch(
            "UPDATE settings SET value = 'off' WHERE key = 'exec';
                        INSERT INTO settings (key, value) VALUES ('exec', 'off')
                        ON CONFLICT (key) DO UPDATE SET value = 'off';",
        )
        .unwrap();
    keeper(&store, &path)
        .upsert(&credential("10.0.0.6"))
        .unwrap();
    assert_eq!(
        keeper(&store, &path).integrity().unwrap(),
        Integrity::Tampered
    );
}

/// A keychain whose reads fail, as a locked or unreachable one does.
struct Unreadable;

impl rustymem_application::SecretVault for Unreadable {
    fn store(
        &self,
        _: &CredentialName,
        _: &rustymem_domain::SecretValue,
    ) -> Result<(), rustymem_application::AppError> {
        Ok(())
    }
    fn read(
        &self,
        _: &CredentialName,
    ) -> Result<Option<rustymem_domain::SecretValue>, rustymem_application::AppError> {
        Err(rustymem_application::AppError::SecretStore {
            detail: "locked".to_owned(),
        })
    }
    fn delete(&self, _: &CredentialName) -> Result<(), rustymem_application::AppError> {
        Ok(())
    }
}

#[test]
fn a_sealed_database_whose_key_cannot_be_read_is_unverified_and_refuses_changes() {
    let dir = tempfile::tempdir().unwrap();
    let (store, path) = sealed(dir.path());
    keeper(&store, &path).reseal().unwrap();
    let locked = SealKeeper::new(&store, &path, Box::new(Unreadable)).unwrap();
    assert_eq!(locked.integrity().unwrap(), Integrity::Unverified);
    let refused = locked.upsert(&credential("10.0.0.7"));
    assert!(matches!(
        refused,
        Err(rustymem_application::AppError::SecretStore { ref detail }) if detail.contains("locked")
    ));
    assert!(
        store
            .find(&CredentialName::new("box").unwrap())
            .unwrap()
            .is_none()
    );
    // Never sealed: no store is merely unavailable.
    let fresh_dir = tempfile::tempdir().unwrap();
    let (fresh, fresh_path) = sealed(fresh_dir.path());
    let none = SealKeeper::new(&fresh, &fresh_path, Box::new(Unreadable)).unwrap();
    assert_eq!(none.integrity().unwrap(), Integrity::Unavailable);
}
