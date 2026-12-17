//! Use case: pack the database and every keychain secret into an encrypted bundle.

use std::path::Path;

use rustymem_domain::{Passphrase, SecretState};

use crate::error::AppError;
use crate::ports::{CredentialRepository, DatabaseBackup, MigrationArchive, SecretVault};
use crate::views::{ExportedMigration, MigrationPayload, MigrationSecret};

/// Writes a migration bundle.
pub struct ExportMigration<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
    database: &'a dyn DatabaseBackup,
    archive: &'a dyn MigrationArchive,
}

impl<'a> ExportMigration<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
        database: &'a dyn DatabaseBackup,
        archive: &'a dyn MigrationArchive,
    ) -> Self {
        Self {
            credentials,
            secrets,
            database,
            archive,
        }
    }

    /// Reads the secrets, takes the database snapshot and seals both into a new file.
    pub fn execute(
        &self,
        file: &Path,
        passphrase: &Passphrase,
    ) -> Result<ExportedMigration, AppError> {
        let secrets = self.collect_secrets()?;
        let payload = MigrationPayload {
            secrets,
            database: self.database.snapshot()?,
        };
        let file_bytes = self.archive.write(file, &payload, passphrase)?;
        Ok(ExportedMigration {
            secrets: payload.secrets.len(),
            file_bytes,
        })
    }

    // Every secret of a credential that has one; the keychain is not asked about the rest.
    fn collect_secrets(&self) -> Result<Vec<MigrationSecret>, AppError> {
        let mut secrets = Vec::new();
        for credential in self.credentials.list(None)? {
            if credential.secret == SecretState::Absent {
                continue;
            }
            if let Some(secret) = self.secrets.read(&credential.name)? {
                secrets.push(MigrationSecret {
                    name: credential.name,
                    secret,
                });
            }
        }
        Ok(secrets)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::migration::fakes::World;

    #[test]
    fn credentials_without_a_secret_are_skipped_and_the_keychain_is_not_asked() {
        let world = World::with_credentials(&[("with-secret", true), ("without", false)]);
        world.keep_secret("with-secret", "s3cret");
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let outcome = ExportMigration::new(&world, &world, &world, &world)
            .execute(Path::new("out.bundle"), &passphrase)
            .unwrap();
        assert_eq!(outcome.secrets, 1);
        assert_eq!(outcome.file_bytes, 7);
        assert_eq!(
            world.events(),
            ["read with-secret", "snapshot", "write out.bundle 1 secrets"]
        );
    }

    #[test]
    fn a_secret_missing_from_the_keychain_is_skipped() {
        let world = World::with_credentials(&[("lost", true)]);
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let outcome = ExportMigration::new(&world, &world, &world, &world)
            .execute(Path::new("out.bundle"), &passphrase)
            .unwrap();
        assert_eq!(outcome.secrets, 0);
    }
}
