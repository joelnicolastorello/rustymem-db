//! Use case: pin the ssh host keys of a credential, so `rustymem ssh` accepts no other.

use rustymem_domain::{
    CommandLine, CredentialName, DomainError, Field, HostKeys, Reason, SecretAction, SecretRequest,
};

use super::{SecretGate, find_existing};
use crate::error::AppError;
use crate::ports::{Clock, CredentialRepository, HostKeyScanner, UnitOfWork};
use crate::transaction::in_transaction;
use crate::views::Pinned;

/// Where the keys come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinSource {
    /// Asked from the host now (`ssh-keyscan`).
    Scan,
    /// Given by the owner, as `ssh-keyscan` or a known-hosts file prints them.
    Given(String),
    /// Remove the pins.
    Clear,
}

/// Pins, replaces or clears the host keys; the first pin needs no approval, a change does.
pub struct PinHostKeys<'a> {
    credentials: &'a dyn CredentialRepository,
    scanner: &'a dyn HostKeyScanner,
    clock: &'a dyn Clock,
    gate: &'a SecretGate<'a>,
    work: &'a dyn UnitOfWork,
}

impl<'a> PinHostKeys<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        scanner: &'a dyn HostKeyScanner,
        clock: &'a dyn Clock,
        gate: &'a SecretGate<'a>,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        Self {
            credentials,
            scanner,
            clock,
            gate,
            work,
        }
    }

    /// Reads or parses the keys and asks the owner when they replace or clear others, outside
    /// any transaction; then saves only if the credential is still the one decided on.
    pub fn execute(&self, name: &str, source: &PinSource) -> Result<Pinned, AppError> {
        let decided = find_existing(self.credentials, &CredentialName::new(name)?)?;
        let mut credential = decided.clone();
        let Some(host) = credential.host.clone() else {
            return Err(DomainError::new(Field::Host, Reason::Empty).into());
        };
        let keys = match source {
            PinSource::Scan => Some(HostKeys::parse(
                &self.scanner.scan(&host, credential.port)?,
            )?),
            PinSource::Given(text) => Some(HostKeys::parse(text)?),
            PinSource::Clear => None,
        };
        if credential.host_keys.is_some() && credential.host_keys != keys {
            self.gate.admit(SecretRequest {
                action: SecretAction::Repin,
                credential: Some(credential.name.clone()),
                command: Some(CommandLine::from_parts(["pin", host.as_str()])),
            })?;
        }
        let fingerprints = keys
            .as_ref()
            .map_or_else(Vec::new, |keys| self.scanner.fingerprints(keys));
        credential.host_keys = keys;
        credential.updated = self.clock.now();
        in_transaction(self.work, || {
            if self.credentials.find(&decided.name)?.as_ref() != Some(&decided) {
                return Err(AppError::Conflict);
            }
            self.credentials.upsert(&credential)
        })?;
        Ok(Pinned {
            name: credential.name,
            fingerprints,
        })
    }
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{Host, Port};

    use super::*;
    use crate::credentials::fakes::Shelf;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::views::Approval;

    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";

    impl HostKeyScanner for Shelf {
        fn scan(&self, _: &Host, _: Option<Port>) -> Result<String, AppError> {
            Ok(KEY.to_owned())
        }
        fn fingerprints(&self, _: &HostKeys) -> Vec<String> {
            vec!["SHA256:x".to_owned()]
        }
    }

    #[test]
    fn a_credential_changed_during_the_scan_is_not_overwritten() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        shelf.raced.set(true);
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let raced = PinHostKeys::new(&shelf, &shelf, &world, &gate, &shelf)
            .execute("box", &PinSource::Scan);
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert!(shelf.stored().host_keys.is_none());
        assert_eq!(shelf.stored().note.unwrap().as_str(), "changed");
        PinHostKeys::new(&shelf, &shelf, &world, &gate, &shelf)
            .execute("box", &PinSource::Scan)
            .unwrap();
        assert!(shelf.stored().host_keys.is_some());
    }
}
