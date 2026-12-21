//! Use case: pack the database and every keychain secret into an encrypted bundle.

use std::path::Path;

use rustymem_domain::{CredentialName, Passphrase, SecretAction, SecretRequest, SecretState};

use crate::credentials::SecretGate;
use crate::error::AppError;
use crate::ports::{
    CredentialRepository, DatabaseBackup, MigrationArchive, SecretReader, UnitOfWork,
};
use crate::transaction::in_transaction;
use crate::views::{ExportedMigration, MigrationPayload, MigrationSecret};

/// The ports a migration export reads from and writes with.
#[derive(Clone, Copy)]
pub struct MigrationExportPorts<'a> {
    pub credentials: &'a dyn CredentialRepository,
    pub secrets: &'a dyn SecretReader,
    pub database: &'a dyn DatabaseBackup,
    pub archive: &'a dyn MigrationArchive,
    pub work: &'a dyn UnitOfWork,
}

/// Writes a migration bundle.
pub struct ExportMigration<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretReader,
    database: &'a dyn DatabaseBackup,
    archive: &'a dyn MigrationArchive,
    gate: &'a SecretGate<'a>,
    work: &'a dyn UnitOfWork,
}

impl<'a> ExportMigration<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(ports: MigrationExportPorts<'a>, gate: &'a SecretGate<'a>) -> Self {
        Self {
            credentials: ports.credentials,
            secrets: ports.secrets,
            database: ports.database,
            archive: ports.archive,
            gate,
            work: ports.work,
        }
    }

    /// Passes the gate once when any secret is stored, then reads the secrets holding the write
    /// lock, so no rustymem write is half done meanwhile, and takes the snapshot right after;
    /// both are sealed into a new file. Any commit by another process between the reads and the
    /// snapshot (a rotation under the same name included) fails with `Conflict`, and so do
    /// secrets that appeared after the approval; a stored secret the keychain does not give
    /// back fails with `SecretsMissing`. Nothing is written in those cases.
    pub fn execute(
        &self,
        file: &Path,
        passphrase: &Passphrase,
    ) -> Result<ExportedMigration, AppError> {
        let approved = !self.stored_names()?.is_empty();
        if approved {
            self.gate.admit(SecretRequest {
                action: SecretAction::MigrateExport,
                credential: None,
                command: None,
            })?;
        }
        let (mark, secrets) = in_transaction(self.work, || {
            let mark = self.database.change_mark()?;
            let expected = self.stored_names()?;
            if !approved && !expected.is_empty() {
                return Err(AppError::Conflict);
            }
            Ok((mark, self.collect_secrets(&expected)?))
        })?;
        let database = self.database.snapshot()?;
        if self.database.change_mark()? != mark {
            return Err(AppError::Conflict);
        }
        let payload = MigrationPayload { secrets, database };
        let file_bytes = self.archive.write(file, &payload, passphrase)?;
        Ok(ExportedMigration {
            secrets: payload.secrets.len(),
            file_bytes,
        })
    }

    // The names of the credentials marked as having a secret.
    fn stored_names(&self) -> Result<Vec<CredentialName>, AppError> {
        Ok(self
            .credentials
            .list(None)?
            .into_iter()
            .filter(|credential| credential.secret == SecretState::Stored)
            .map(|credential| credential.name)
            .collect())
    }

    // Every expected secret; the keychain is not asked about the rest, and none may be missing.
    fn collect_secrets(
        &self,
        expected: &[CredentialName],
    ) -> Result<Vec<MigrationSecret>, AppError> {
        let mut secrets = Vec::new();
        let mut missing = Vec::new();
        for name in expected {
            match self.secrets.read(name)? {
                Some(secret) => secrets.push(MigrationSecret {
                    name: name.clone(),
                    secret,
                }),
                None => missing.push(name.as_str().to_owned()),
            }
        }
        if missing.is_empty() {
            Ok(secrets)
        } else {
            Err(AppError::SecretsMissing { names: missing })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::{AppError, Refusal};
    use crate::migration::fakes::World;
    use crate::views::Approval;

    // The ports of a test export: credentials from one fake, the rest from the world.
    fn ports<'a>(
        credentials: &'a dyn CredentialRepository,
        world: &'a World,
    ) -> MigrationExportPorts<'a> {
        MigrationExportPorts {
            credentials,
            secrets: world,
            database: world,
            archive: world,
            work: world,
        }
    }

    #[test]
    fn credentials_without_a_secret_are_skipped_and_the_keychain_is_not_asked() {
        let world = World::with_credentials(&[("with-secret", true), ("without", false)]);
        world.keep_secret("with-secret", "s3cret");
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let outcome = ExportMigration::new(ports(&world, &world), &gate)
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
    fn a_commit_by_another_process_before_the_snapshot_writes_nothing() {
        let world = World::with_credentials(&[("with-secret", true)]);
        world.keep_secret("with-secret", "s3cret");
        world.write_meanwhile();
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let raced = ExportMigration::new(ports(&world, &world), &gate)
            .execute(Path::new("out.bundle"), &passphrase);
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert!(
            !world
                .events()
                .iter()
                .any(|event| event.starts_with("write"))
        );
    }

    #[test]
    fn a_secret_missing_from_the_keychain_fails_and_writes_nothing() {
        let world = World::with_credentials(&[("lost", true), ("kept", true)]);
        world.keep_secret("kept", "s3cret");
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let failed = ExportMigration::new(ports(&world, &world), &gate)
            .execute(Path::new("out.bundle"), &passphrase);
        assert!(matches!(
            failed,
            Err(AppError::SecretsMissing { ref names }) if names == &["lost"]
        ));
        assert!(
            !world
                .events()
                .iter()
                .any(|event| event.starts_with("write"))
        );
    }

    #[test]
    fn a_denied_export_writes_nothing_even_with_approvals_off() {
        let world = World::with_credentials(&[("with-secret", true)]);
        world.keep_secret("with-secret", "s3cret");
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let gates = GateWorld::new(Approval::Denied);
        let gate = gates.gate();
        let refused = ExportMigration::new(ports(&world, &world), &gate)
            .execute(Path::new("out.bundle"), &passphrase);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(world.events().len(), 0);
    }

    /// No credentials at the first listing, then the world's: a secret stored after the
    /// approval was decided.
    struct Changing<'a> {
        world: &'a World,
        lists: std::cell::Cell<u32>,
    }

    impl CredentialRepository for Changing<'_> {
        fn find(
            &self,
            name: &CredentialName,
        ) -> Result<Option<rustymem_domain::Credential>, AppError> {
            CredentialRepository::find(self.world, name)
        }
        fn upsert(&self, credential: &rustymem_domain::Credential) -> Result<(), AppError> {
            self.world.upsert(credential)
        }
        fn delete(&self, name: &CredentialName) -> Result<(), AppError> {
            CredentialRepository::delete(self.world, name)
        }
        fn list(
            &self,
            topic: Option<&rustymem_domain::TopicName>,
        ) -> Result<Vec<rustymem_domain::Credential>, AppError> {
            self.lists.set(self.lists.get() + 1);
            if self.lists.get() == 1 {
                return Ok(Vec::new());
            }
            self.world.list(topic)
        }
    }

    #[test]
    fn a_secret_stored_after_the_approval_check_writes_nothing() {
        let world = World::with_credentials(&[("with-secret", true)]);
        world.keep_secret("with-secret", "s3cret");
        let changing = Changing {
            world: &world,
            lists: std::cell::Cell::new(0),
        };
        let passphrase = Passphrase::new("correct horse battery").unwrap();
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let failed = ExportMigration::new(ports(&changing, &world), &gate)
            .execute(Path::new("out.bundle"), &passphrase);
        assert!(matches!(failed, Err(AppError::Conflict)));
        assert!(
            !world
                .events()
                .iter()
                .any(|event| event.starts_with("write"))
        );
    }
}
