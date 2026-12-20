//! Use case: restore the database and the keychain secrets from an encrypted bundle.

use std::collections::BTreeSet;
use std::path::PathBuf;

use rustymem_domain::{CredentialName, Passphrase, SecretValue, SettingKey, Settings};

use crate::error::{AppError, BundleFailure, Entity};
use crate::ports::{
    CredentialRepository, DatabaseBackup, MemoryRepository, MigrationArchive, SecretVault,
    SettingsRepository, TopicRepository, UnitOfWork,
};
use crate::transaction::in_transaction;
use crate::views::{ImportedMigration, MemoryFilter, MigrationSecret};

/// What to restore and how.
pub struct MigrationImportInput {
    pub file: PathBuf,
    pub passphrase: Passphrase,
    /// Replace a database that holds data, after copying it to `safety_copy`.
    pub replace: bool,
    /// Where the current database is copied first when `replace` is set.
    pub safety_copy: PathBuf,
}

/// The ports of a migration import.
pub struct MigrationImportPorts<'a> {
    pub archive: &'a dyn MigrationArchive,
    pub database: &'a dyn DatabaseBackup,
    pub memories: &'a dyn MemoryRepository,
    pub topics: &'a dyn TopicRepository,
    pub credentials: &'a dyn CredentialRepository,
    pub settings: &'a dyn SettingsRepository,
    pub secrets: &'a dyn SecretVault,
    pub work: &'a dyn UnitOfWork,
}

/// What the keychain held under a name before the import wrote it.
type Previous = (CredentialName, Option<SecretValue>);

/// Restores a migration bundle.
pub struct ImportMigration<'a> {
    ports: MigrationImportPorts<'a>,
}

impl<'a> ImportMigration<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(ports: MigrationImportPorts<'a>) -> Self {
        Self { ports }
    }

    /// Opens the bundle and checks its image and its secrets against each other before
    /// anything changes, so a wrong passphrase or a bad bundle changes nothing. Then, in one
    /// transaction: refuses a database that holds data (or, on `--replace`, one written to after
    /// its copy was taken), stores the secrets, replaces the rows and keeps every local
    /// protection the bundle's settings would weaken. If any step or the commit fails, the
    /// database is rolled back and the keychain gets back what it held.
    pub fn execute(&self, input: &MigrationImportInput) -> Result<ImportedMigration, AppError> {
        let payload = self.ports.archive.read(&input.file, &input.passphrase)?;
        let image_names = self.ports.database.inspect(&payload.database)?;
        matching_secrets(&payload.secrets, &image_names)?;
        let copied = if input.replace {
            let mark = self.ports.database.change_mark()?;
            self.ports.database.copy_to(&input.safety_copy)?;
            Some(mark)
        } else {
            None
        };
        let mut written = Vec::new();
        let restored = in_transaction(self.ports.work, || {
            // A failed step takes the keychain back while the write lock is still held.
            self.restore_locked(copied, &payload.secrets, &payload.database, &mut written)
                .map_err(|error| self.take_back(&std::mem::take(&mut written), error))
        });
        // Only a failed commit leaves secrets written; they are taken back after the rollback.
        let kept_settings = restored.map_err(|error| self.take_back(&written, error))?;
        Ok(ImportedMigration {
            secrets: payload.secrets.len(),
            database_bytes: payload.database.len(),
            safety_copy: copied.map(|_| input.safety_copy.clone()),
            kept_settings,
        })
    }

    // The steps inside the transaction; `written` keeps what the keychain held.
    fn restore_locked(
        &self,
        copied: Option<i64>,
        secrets: &[MigrationSecret],
        image: &[u8],
        written: &mut Vec<Previous>,
    ) -> Result<Vec<SettingKey>, AppError> {
        self.guard(copied)?;
        *written = self.store_secrets(secrets)?;
        let local = self.ports.settings.load()?;
        self.ports.database.restore(image)?;
        self.keep_protections(&local)
    }

    // Without a copy, the database must hold nothing; with one, nobody may have written since
    // the copy was taken, or that write would be lost with nothing to keep it.
    fn guard(&self, copied: Option<i64>) -> Result<(), AppError> {
        let unsafe_to_replace = match copied {
            Some(mark) => self.ports.database.change_mark()? != mark,
            None => self.holds_data()?,
        };
        match (unsafe_to_replace, copied) {
            (false, _) => Ok(()),
            (true, Some(_)) => Err(AppError::Conflict),
            (true, None) => Err(AppError::AlreadyExists {
                entity: Entity::Database,
                name: "database".to_owned(),
            }),
        }
    }

    // Puts back each local protection the restored settings weakened; returns their keys.
    fn keep_protections(&self, local: &Settings) -> Result<Vec<SettingKey>, AppError> {
        let restored = self.ports.settings.load()?;
        let kept = restored.keeping_protections(local);
        let changed: Vec<SettingKey> = SettingKey::ALL
            .into_iter()
            .filter(|key| kept.value_of(*key) != restored.value_of(*key))
            .collect();
        for key in &changed {
            self.ports.settings.store(*key, &kept)?;
        }
        Ok(changed)
    }

    // Stores each secret, remembering what the keychain held; a failure takes back the ones
    // already written.
    fn store_secrets(&self, entries: &[MigrationSecret]) -> Result<Vec<Previous>, AppError> {
        let mut written = Vec::with_capacity(entries.len());
        for entry in entries {
            let previous = match self.ports.secrets.read(&entry.name) {
                Ok(previous) => previous,
                Err(error) => return Err(self.take_back(&written, error)),
            };
            written.push((entry.name.clone(), previous));
            if let Err(error) = self.ports.secrets.store(&entry.name, &entry.secret) {
                return Err(self.take_back(&written, error));
            }
        }
        Ok(written)
    }

    // Gives the keychain back what it held, newest first; the original error is kept, with the
    // names that could not be taken back.
    fn take_back(&self, written: &[Previous], error: AppError) -> AppError {
        let failed: Vec<&str> = written
            .iter()
            .rev()
            .filter(|(name, previous)| {
                match previous {
                    Some(old) => self.ports.secrets.store(name, old),
                    None => self.ports.secrets.delete(name),
                }
                .is_err()
            })
            .map(|(name, _)| name.as_str())
            .collect();
        if failed.is_empty() {
            return error;
        }
        AppError::SecretStore {
            detail: format!("{error}; not taken back: {}", failed.join(", ")),
        }
    }

    // Whether the current database holds anything of its own: a memory (archived or not), a
    // credential, a described topic or a changed setting.
    fn holds_data(&self) -> Result<bool, AppError> {
        let memories = self.ports.memories;
        Ok(!memories.summaries(&MemoryFilter::Active)?.is_empty()
            || !memories.summaries(&MemoryFilter::Archived)?.is_empty()
            || !self.ports.credentials.list(None)?.is_empty()
            || self
                .ports
                .topics
                .list()?
                .iter()
                .any(|topic| topic.description.is_some())
            || self.ports.settings.load()? != Settings::default())
    }
}

/// The bundle's secrets and the credentials its image marks as stored must match one to one.
fn matching_secrets(
    secrets: &[MigrationSecret],
    image_names: &[CredentialName],
) -> Result<(), AppError> {
    let bundled: BTreeSet<&str> = secrets.iter().map(|entry| entry.name.as_str()).collect();
    let expected: BTreeSet<&str> = image_names.iter().map(CredentialName::as_str).collect();
    if bundled.len() == secrets.len() && expected.len() == image_names.len() && bundled == expected
    {
        Ok(())
    } else {
        Err(AppError::Bundle(BundleFailure::SecretsMismatch))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migration::fakes::World;

    fn input(replace: bool) -> MigrationImportInput {
        MigrationImportInput {
            file: PathBuf::from("in.bundle"),
            passphrase: Passphrase::new("correct horse battery").unwrap(),
            replace,
            safety_copy: PathBuf::from("before.db"),
        }
    }

    fn import(world: &World) -> ImportMigration<'_> {
        ImportMigration::new(MigrationImportPorts {
            archive: world,
            database: world,
            memories: world,
            topics: world,
            credentials: world,
            settings: world,
            secrets: world,
            work: world,
        })
    }

    #[test]
    fn a_database_with_data_is_refused_without_replace_and_nothing_changes() {
        let world = World::with_credentials(&[("box", false)]);
        let error = import(&world).execute(&input(false)).unwrap_err();
        assert!(matches!(
            error,
            AppError::AlreadyExists {
                entity: Entity::Database,
                ..
            }
        ));
        assert_eq!(world.events(), ["read in.bundle"]);
    }

    #[test]
    fn an_empty_database_is_restored_with_its_secrets() {
        let world = World::with_credentials(&[]);
        world.bundle_with_secret("box", "s3cret");
        let done = import(&world).execute(&input(false)).unwrap();
        assert_eq!((done.secrets, done.safety_copy), (1, None));
        assert_eq!(
            world.events(),
            ["read in.bundle", "read box", "store box", "restore 4 bytes"]
        );
    }

    #[test]
    fn replace_copies_the_current_database_before_restoring() {
        let world = World::with_credentials(&[("box", false)]);
        world.bundle_with_secret("other", "s3cret");
        let done = import(&world).execute(&input(true)).unwrap();
        assert_eq!(done.safety_copy, Some(PathBuf::from("before.db")));
        assert_eq!(
            world.events(),
            [
                "read in.bundle",
                "copy_to before.db",
                "read other",
                "store other",
                "restore 4 bytes"
            ]
        );
    }

    #[test]
    fn a_failed_read_touches_neither_the_database_nor_the_keychain() {
        let world = World::with_credentials(&[("box", false)]);
        world.fail_reading();
        assert!(import(&world).execute(&input(true)).is_err());
        assert_eq!(world.events(), ["read in.bundle"]);
    }

    #[test]
    fn a_failed_restore_gives_the_keychain_back_what_it_held() {
        let world = World::with_credentials(&[]);
        world.keep_secret("box", "before");
        world.bundle_with_secret("box", "from-bundle");
        world.fail_restoring();
        assert!(import(&world).execute(&input(false)).is_err());
        assert_eq!(world.secret("box").as_deref(), Some("before"));
    }

    #[test]
    fn a_bundle_whose_secrets_do_not_match_its_image_changes_nothing() {
        let world = World::with_credentials(&[]);
        world.bundle_with_secret("box", "s3cret");
        world.image_expects(&["box", "other"]);
        let error = import(&world).execute(&input(false)).unwrap_err();
        assert!(matches!(
            error,
            AppError::Bundle(BundleFailure::SecretsMismatch)
        ));
        assert_eq!(world.events(), ["read in.bundle"]);

        let twice = World::with_credentials(&[]);
        twice.bundle_twice("box");
        assert!(matches!(
            import(&twice).execute(&input(false)),
            Err(AppError::Bundle(BundleFailure::SecretsMismatch))
        ));
        assert_eq!(twice.secret("box"), None);
    }

    #[test]
    fn a_write_after_the_safety_copy_stops_the_replace() {
        let world = World::with_credentials(&[("box", false)]);
        world.bundle_with_secret("other", "s3cret");
        world.write_meanwhile();
        assert!(matches!(
            import(&world).execute(&input(true)),
            Err(AppError::Conflict)
        ));
        assert_eq!(world.events(), ["read in.bundle", "copy_to before.db"]);
        assert_eq!(world.secret("other"), None);
    }

    #[test]
    fn the_bundle_never_weakens_a_local_protection() {
        let world = World::with_credentials(&[]);
        let here = Settings::default().with(SettingKey::Exec, "off").unwrap();
        let bundle = Settings::default()
            .with(SettingKey::RevealConfirm, "off")
            .unwrap()
            .with(SettingKey::IndexBudget, "5000")
            .unwrap();
        world.settings_here_and_in_bundle(here, bundle);
        let done = import(&world).execute(&input(true)).unwrap();
        let now = world.settings_now();
        assert_eq!(now.reveal_confirm, rustymem_domain::RevealConfirm::On);
        assert!(!now.exec);
        assert_eq!(now.index_budget.get(), 5000);
        assert_eq!(
            done.kept_settings,
            [SettingKey::RevealConfirm, SettingKey::Exec]
        );
    }

    #[test]
    fn described_topics_or_changed_settings_count_as_data() {
        let world = World::with_credentials(&[]);
        world.describe_a_topic();
        assert!(matches!(
            import(&world).execute(&input(false)),
            Err(AppError::AlreadyExists { .. })
        ));
    }
}
