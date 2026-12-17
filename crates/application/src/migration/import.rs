//! Use case: restore the database and the keychain secrets from an encrypted bundle.

use std::path::PathBuf;

use rustymem_domain::Passphrase;

use crate::error::{AppError, Entity};
use crate::ports::{
    CredentialRepository, DatabaseBackup, MemoryRepository, MigrationArchive, SecretVault,
};
use crate::views::{ImportedMigration, MemoryFilter};

/// What to restore and how.
pub struct MigrationImportInput {
    pub file: PathBuf,
    pub passphrase: Passphrase,
    /// Replace a database that holds data, after copying it to `safety_copy`.
    pub replace: bool,
    /// Where the current database is copied first when `replace` is set.
    pub safety_copy: PathBuf,
}

/// Restores a migration bundle.
pub struct ImportMigration<'a> {
    archive: &'a dyn MigrationArchive,
    database: &'a dyn DatabaseBackup,
    memories: &'a dyn MemoryRepository,
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
}

impl<'a> ImportMigration<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        archive: &'a dyn MigrationArchive,
        database: &'a dyn DatabaseBackup,
        memories: &'a dyn MemoryRepository,
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
    ) -> Self {
        Self {
            archive,
            database,
            memories,
            credentials,
            secrets,
        }
    }

    /// Opens the bundle first, so a wrong passphrase changes nothing; then guards or copies the
    /// current database, restores the image and stores every secret.
    pub fn execute(&self, input: &MigrationImportInput) -> Result<ImportedMigration, AppError> {
        let payload = self.archive.read(&input.file, &input.passphrase)?;
        let safety_copy = if input.replace {
            self.database.copy_to(&input.safety_copy)?;
            Some(input.safety_copy.clone())
        } else if self.holds_data()? {
            return Err(AppError::AlreadyExists {
                entity: Entity::Database,
                name: "database".to_owned(),
            });
        } else {
            None
        };
        self.database.restore(&payload.database)?;
        for entry in &payload.secrets {
            self.secrets.store(&entry.name, &entry.secret)?;
        }
        Ok(ImportedMigration {
            secrets: payload.secrets.len(),
            database_bytes: payload.database.len(),
            safety_copy,
        })
    }

    // Whether the current database has any memory (archived or not) or credential.
    fn holds_data(&self) -> Result<bool, AppError> {
        Ok(!self.memories.summaries(&MemoryFilter::Active)?.is_empty()
            || !self.memories.summaries(&MemoryFilter::Archived)?.is_empty()
            || !self.credentials.list(None)?.is_empty())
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
        ImportMigration::new(world, world, world, world, world)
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
            ["read in.bundle", "restore 4 bytes", "store box"]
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
                "restore 4 bytes",
                "store other"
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
}
