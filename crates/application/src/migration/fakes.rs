//! One in-memory world that implements every port the migration use cases touch.

use std::cell::RefCell;
use std::path::Path;

use rustymem_domain::{
    Credential, CredentialKind, CredentialName, Memory, MemoryName, Passphrase, SecretState,
    SecretValue, Timestamp, TopicName,
};

use crate::error::{AppError, BundleFailure};
use crate::ports::{
    CredentialRepository, DatabaseBackup, MemoryRepository, MigrationArchive, SecretVault,
};
use crate::views::{MemoryFilter, MemorySummary, MigrationPayload, MigrationSecret};

/// Keeps the credentials, keychain and bundle in memory and logs every call in order.
pub(super) struct World {
    credentials: Vec<Credential>,
    secrets: RefCell<Vec<(String, String)>>,
    bundle: RefCell<Option<Vec<(String, String)>>>,
    read_fails: RefCell<bool>,
    events: RefCell<Vec<String>>,
}

impl World {
    /// Credentials given as name and whether the database marks them as holding a secret.
    pub(super) fn with_credentials(items: &[(&str, bool)]) -> Self {
        let credentials = items
            .iter()
            .map(|(name, stored)| credential(name, *stored))
            .collect();
        Self {
            credentials,
            secrets: RefCell::new(Vec::new()),
            bundle: RefCell::new(None),
            read_fails: RefCell::new(false),
            events: RefCell::new(Vec::new()),
        }
    }

    /// Puts a secret in the fake keychain.
    pub(super) fn keep_secret(&self, name: &str, secret: &str) {
        self.secrets
            .borrow_mut()
            .push((name.to_owned(), secret.to_owned()));
    }

    /// Makes `read` of the archive return one secret.
    pub(super) fn bundle_with_secret(&self, name: &str, secret: &str) {
        *self.bundle.borrow_mut() = Some(vec![(name.to_owned(), secret.to_owned())]);
    }

    /// Makes `read` of the archive fail as a wrong passphrase.
    pub(super) fn fail_reading(&self) {
        *self.read_fails.borrow_mut() = true;
    }

    pub(super) fn events(&self) -> Vec<String> {
        self.events.borrow().clone()
    }

    fn note(&self, event: String) {
        self.events.borrow_mut().push(event);
    }
}

fn credential(name: &str, stored: bool) -> Credential {
    Credential {
        name: CredentialName::new(name).unwrap(),
        topic: TopicName::new("work").unwrap(),
        kind: CredentialKind::Other,
        host: None,
        port: None,
        username: None,
        note: None,
        secret: if stored {
            SecretState::Stored
        } else {
            SecretState::Absent
        },
        binding: rustymem_domain::Binding::Open,
        host_keys: None,
        created: Timestamp::from_unix_seconds(1),
        updated: Timestamp::from_unix_seconds(1),
    }
}

impl CredentialRepository for World {
    fn find(&self, _name: &CredentialName) -> Result<Option<Credential>, AppError> {
        Ok(None)
    }
    fn upsert(&self, _credential: &Credential) -> Result<(), AppError> {
        Ok(())
    }
    fn delete(&self, _name: &CredentialName) -> Result<(), AppError> {
        Ok(())
    }
    fn list(&self, _topic: Option<&TopicName>) -> Result<Vec<Credential>, AppError> {
        Ok(self.credentials.clone())
    }
}

impl SecretVault for World {
    fn store(&self, name: &CredentialName, _secret: &SecretValue) -> Result<(), AppError> {
        self.note(format!("store {}", name.as_str()));
        Ok(())
    }
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        self.note(format!("read {}", name.as_str()));
        let found = self
            .secrets
            .borrow()
            .iter()
            .find(|(stored, _)| stored == name.as_str())
            .map(|(_, secret)| SecretValue::new(secret).unwrap());
        Ok(found)
    }
    fn delete(&self, _name: &CredentialName) -> Result<(), AppError> {
        Ok(())
    }
}

impl DatabaseBackup for World {
    fn copy_to(&self, file: &Path) -> Result<(), AppError> {
        self.note(format!("copy_to {}", file.display()));
        Ok(())
    }
    fn snapshot(&self) -> Result<Vec<u8>, AppError> {
        self.note("snapshot".to_owned());
        Ok(b"SQLi".to_vec())
    }
    fn restore(&self, image: &[u8]) -> Result<(), AppError> {
        self.note(format!("restore {} bytes", image.len()));
        Ok(())
    }
}

impl MigrationArchive for World {
    fn write(
        &self,
        file: &Path,
        payload: &MigrationPayload,
        _passphrase: &Passphrase,
    ) -> Result<u64, AppError> {
        self.note(format!(
            "write {} {} secrets",
            file.display(),
            payload.secrets.len()
        ));
        Ok(7)
    }
    fn read(&self, file: &Path, _passphrase: &Passphrase) -> Result<MigrationPayload, AppError> {
        self.note(format!("read {}", file.display()));
        if *self.read_fails.borrow() {
            return Err(AppError::Bundle(BundleFailure::WrongPassphraseOrDamaged));
        }
        let secrets = self
            .bundle
            .borrow()
            .clone()
            .unwrap_or_default()
            .iter()
            .map(|(name, secret)| MigrationSecret {
                name: CredentialName::new(name).unwrap(),
                secret: SecretValue::new(secret).unwrap(),
            })
            .collect();
        Ok(MigrationPayload {
            secrets,
            database: b"SQLi".to_vec(),
        })
    }
}

impl MemoryRepository for World {
    fn find(&self, _name: &MemoryName) -> Result<Option<Memory>, AppError> {
        Ok(None)
    }
    fn insert(&self, _memory: &Memory) -> Result<(), AppError> {
        Ok(())
    }
    fn update(&self, _memory: &Memory) -> Result<(), AppError> {
        Ok(())
    }
    fn purge(&self, _name: &MemoryName) -> Result<(), AppError> {
        Ok(())
    }
    fn summaries(&self, _filter: &MemoryFilter) -> Result<Vec<MemorySummary>, AppError> {
        Ok(Vec::new())
    }
    fn record_reads(&self, _names: &[MemoryName], _at: Timestamp) -> Result<(), AppError> {
        Ok(())
    }
    fn all(&self) -> Result<Vec<Memory>, AppError> {
        Ok(Vec::new())
    }
}
