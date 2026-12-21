//! One in-memory world that implements every port the migration use cases touch.

use std::cell::{Cell, RefCell};
use std::path::Path;

use rustymem_domain::{
    Credential, CredentialKind, CredentialName, Description, Memory, MemoryName, Passphrase,
    SecretState, SecretValue, SettingKey, Settings, Timestamp, TopicName,
};

use crate::error::{AppError, BundleFailure};
use crate::ports::{
    CredentialRepository, CredentialSecrets, DatabaseBackup, MemoryRepository, MigrationArchive,
    SecretReader, SettingsRepository, TopicRepository, UnitOfWork,
};
use crate::vault::fakes::Versions;
use crate::vault::{SecretSlot, StagedSecret, VaultSummary};
use crate::views::{MemoryFilter, MemorySummary, MigrationPayload, MigrationSecret, TopicSummary};

/// Keeps the credentials, keychain and bundle in memory and logs every call in order.
pub(super) struct World {
    credentials: Vec<Credential>,
    secrets: Versions,
    bundle: RefCell<Option<Vec<(String, String)>>>,
    read_fails: RefCell<bool>,
    restore_fails: RefCell<bool>,
    described: RefCell<bool>,
    events: RefCell<Vec<String>>,
    image_names: RefCell<Option<Vec<String>>>,
    mark: Cell<i64>,
    written_meanwhile: Cell<bool>,
    settings: RefCell<Settings>,
    bundle_settings: RefCell<Option<Settings>>,
    /// The database keeps a secret log or a seal.
    pub(super) history: Cell<bool>,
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
            secrets: Versions::default(),
            bundle: RefCell::new(None),
            read_fails: RefCell::new(false),
            restore_fails: RefCell::new(false),
            described: RefCell::new(false),
            events: RefCell::new(Vec::new()),
            image_names: RefCell::new(None),
            mark: Cell::new(0),
            written_meanwhile: Cell::new(false),
            settings: RefCell::new(Settings::default()),
            bundle_settings: RefCell::new(None),
            history: Cell::new(false),
        }
    }

    /// Makes the image mark these credentials as stored, whatever the bundle holds.
    pub(super) fn image_expects(&self, names: &[&str]) {
        *self.image_names.borrow_mut() = Some(names.iter().map(|&name| name.to_owned()).collect());
    }

    /// Makes another process write between any two looks at the change mark.
    pub(super) fn write_meanwhile(&self) {
        self.written_meanwhile.set(true);
    }

    /// Gives the database these settings now and the image the other ones.
    pub(super) fn settings_here_and_in_bundle(&self, here: Settings, bundle: Settings) {
        *self.settings.borrow_mut() = here;
        *self.bundle_settings.borrow_mut() = Some(bundle);
    }

    /// The settings the database holds now.
    pub(super) fn settings_now(&self) -> Settings {
        self.settings.borrow().clone()
    }

    /// Makes `bundle_with_secret` hold two entries under one name.
    pub(super) fn bundle_twice(&self, name: &str) {
        *self.bundle.borrow_mut() = Some(vec![
            (name.to_owned(), "one".to_owned()),
            (name.to_owned(), "two".to_owned()),
        ]);
        self.image_expects(&[name]);
    }

    /// Puts a secret in the fake keychain, as the shared service of 0.8 kept it.
    pub(super) fn keep_secret(&self, name: &str, secret: &str) {
        self.secrets.share(name, secret);
    }

    /// Makes `read` of the archive return one secret.
    pub(super) fn bundle_with_secret(&self, name: &str, secret: &str) {
        *self.bundle.borrow_mut() = Some(vec![(name.to_owned(), secret.to_owned())]);
    }

    /// Makes `read` of the archive fail as a wrong passphrase.
    pub(super) fn fail_reading(&self) {
        *self.read_fails.borrow_mut() = true;
    }

    /// Makes `restore` fail, as a bad image does.
    pub(super) fn fail_restoring(&self) {
        *self.restore_fails.borrow_mut() = true;
    }

    /// Gives the database a topic with a description.
    pub(super) fn describe_a_topic(&self) {
        *self.described.borrow_mut() = true;
    }

    /// The secret the keychain holds under a name.
    pub(super) fn secret(&self, name: &str) -> Option<String> {
        self.secrets.secret_of(name)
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

impl SecretReader for World {
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        self.note(format!("read {}", name.as_str()));
        self.secrets.read(name)
    }
    fn current(&self, name: &CredentialName) -> Result<SecretSlot, AppError> {
        self.secrets.current(name)
    }
}

impl CredentialSecrets for World {
    fn reserve(&self, name: &CredentialName) -> Result<StagedSecret, AppError> {
        self.secrets.reserve(name)
    }
    fn stage(&self, name: &CredentialName, secret: &SecretValue) -> Result<StagedSecret, AppError> {
        self.note(format!("stage {}", name.as_str()));
        self.secrets.stage(name, secret)
    }
    fn adopt(&self, staged: &StagedSecret) -> Result<(), AppError> {
        self.note(format!("adopt {}", staged.name.as_str()));
        self.secrets.adopt(staged)
    }
    fn retire(&self, name: &CredentialName) -> Result<(), AppError> {
        self.note(format!("retire {}", name.as_str()));
        self.secrets.retire(name)
    }
    fn discard(&self, staged: &StagedSecret) -> Result<(), AppError> {
        self.note(format!("discard {}", staged.name.as_str()));
        self.secrets.discard(staged)
    }
    fn settle(&self) -> Result<usize, AppError> {
        self.secrets.settle()
    }
    fn summary(&self) -> Result<VaultSummary, AppError> {
        self.secrets.summary()
    }
    fn claim_here(&self) -> Result<(), AppError> {
        self.secrets.claim_here()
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
    fn inspect(&self, _image: &[u8]) -> Result<Vec<CredentialName>, AppError> {
        let names = self.image_names.borrow().clone().unwrap_or_else(|| {
            self.bundle
                .borrow()
                .clone()
                .unwrap_or_default()
                .into_iter()
                .map(|(name, _)| name)
                .collect()
        });
        Ok(names
            .iter()
            .map(|name| CredentialName::new(name).unwrap())
            .collect())
    }
    fn change_mark(&self) -> Result<i64, AppError> {
        let mark = self.mark.get();
        if self.written_meanwhile.get() {
            self.mark.set(mark + 1);
        }
        Ok(mark)
    }
    fn holds_history(&self) -> Result<bool, AppError> {
        Ok(self.history.get())
    }
    fn restore(&self, image: &[u8]) -> Result<(), AppError> {
        self.note(format!("restore {} bytes", image.len()));
        if *self.restore_fails.borrow() {
            return Err(AppError::Bundle(BundleFailure::DatabaseImage));
        }
        if let Some(bundle) = self.bundle_settings.borrow().clone() {
            *self.settings.borrow_mut() = bundle;
        }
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
    fn record_reads(&self, names: &[MemoryName], _at: Timestamp) -> Result<usize, AppError> {
        Ok(names.len())
    }
    fn longer_than(&self, _bytes: usize) -> Result<Vec<(MemoryName, usize)>, AppError> {
        Ok(Vec::new())
    }
    fn all(&self) -> Result<Vec<Memory>, AppError> {
        Ok(Vec::new())
    }
}

impl TopicRepository for World {
    fn ensure(&self, _: &TopicName, _: Timestamp) -> Result<(), AppError> {
        Ok(())
    }
    fn describe(&self, _: &TopicName, _: &Description, _: Timestamp) -> Result<(), AppError> {
        Ok(())
    }
    fn list(&self) -> Result<Vec<TopicSummary>, AppError> {
        if !*self.described.borrow() {
            return Ok(Vec::new());
        }
        Ok(vec![TopicSummary {
            name: TopicName::new("work").unwrap(),
            description: Some(Description::new("Kept").unwrap()),
            memories: 0,
            credentials: 0,
        }])
    }
}

impl SettingsRepository for World {
    fn load(&self) -> Result<Settings, AppError> {
        Ok(self.settings.borrow().clone())
    }
    fn store(&self, key: SettingKey, settings: &Settings) -> Result<(), AppError> {
        let value = settings.value_of(key);
        let changed = self.settings.borrow().with(key, &value)?;
        *self.settings.borrow_mut() = changed;
        Ok(())
    }
}

impl UnitOfWork for World {
    // A failed operation leaves the secret records as they were, as a rollback does.
    fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
        let before = self.secrets.records.borrow().clone();
        let result = operation();
        if result.is_err() {
            *self.secrets.records.borrow_mut() = before;
        }
        result
    }
}
