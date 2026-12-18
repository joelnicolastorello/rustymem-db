//! Use case: pack the database and every keychain secret into an encrypted bundle.

use std::path::Path;

use rustymem_domain::{Passphrase, SecretAction, SecretRequest, SecretState};

use crate::credentials::SecretGate;
use crate::error::AppError;
use crate::ports::{CredentialRepository, DatabaseBackup, MigrationArchive, SecretVault};
use crate::views::{ExportedMigration, MigrationPayload, MigrationSecret};

/// Writes a migration bundle.
pub struct ExportMigration<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
    database: &'a dyn DatabaseBackup,
    archive: &'a dyn MigrationArchive,
    gate: &'a SecretGate<'a>,
}

impl<'a> ExportMigration<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
        database: &'a dyn DatabaseBackup,
        archive: &'a dyn MigrationArchive,
        gate: &'a SecretGate<'a>,
    ) -> Self {
        Self {
            credentials,
            secrets,
            database,
            archive,
            gate,
        }
    }

    /// Passes the gate once when any secret is stored, then reads the secrets, takes the
    /// database snapshot and seals both into a new file.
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
        let stored: Vec<_> = self
            .credentials
            .list(None)?
            .into_iter()
            .filter(|credential| credential.secret == SecretState::Stored)
            .collect();
        if !stored.is_empty() {
            self.gate.admit(SecretRequest {
                action: SecretAction::MigrateExport,
                credential: None,
                command: None,
            })?;
        }
        let mut secrets = Vec::new();
        for credential in stored {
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
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::{AppError, Refusal};
    use crate::migration::fakes::World;
    use crate::views::Approval;

    #[test]
    fn credentials_without_a_secret_are_skipped_and_the_keychain_is_not_asked() {
        let world = World::with_credentials(&[("with-secret", true), ("without", false)]);
        world.keep_secret("with-secret", "s3cret");
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let outcome = ExportMigration::new(&world, &world, &world, &world, &gate)
            .execute(Path::new("out.bundle"), &passphrase)
            .unwrap();
        assert_eq!(gates.outcomes(), ["approved"]);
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
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let outcome = ExportMigration::new(&world, &world, &world, &world, &gate)
            .execute(Path::new("out.bundle"), &passphrase)
            .unwrap();
        assert_eq!(outcome.secrets, 0);
    }

    #[test]
    fn a_denied_export_writes_nothing_even_with_approvals_off() {
        let world = World::with_credentials(&[("with-secret", true)]);
        world.keep_secret("with-secret", "s3cret");
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let gates = GateWorld::new(Approval::Denied);
        let gate = gates.gate();
        let refused = ExportMigration::new(&world, &world, &world, &world, &gate)
            .execute(Path::new("out.bundle"), &passphrase);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(world.events().len(), 0);
    }
}
