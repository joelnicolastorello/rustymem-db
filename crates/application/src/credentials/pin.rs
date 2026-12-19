//! Use case: pin the ssh host keys of a credential, so `rustymem ssh` accepts no other.

use rustymem_domain::{
    CommandLine, CredentialName, DomainError, Field, HostKeys, Reason, SecretAction, SecretRequest,
};

use super::{SecretGate, find_existing};
use crate::error::AppError;
use crate::ports::{Clock, CredentialRepository, HostKeyScanner};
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
}

impl<'a> PinHostKeys<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        scanner: &'a dyn HostKeyScanner,
        clock: &'a dyn Clock,
        gate: &'a SecretGate<'a>,
    ) -> Self {
        Self {
            credentials,
            scanner,
            clock,
            gate,
        }
    }

    /// Reads or parses the keys, asks the owner when they replace or clear others, and saves.
    pub fn execute(&self, name: &str, source: &PinSource) -> Result<Pinned, AppError> {
        let mut credential = find_existing(self.credentials, &CredentialName::new(name)?)?;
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
        self.credentials.upsert(&credential)?;
        Ok(Pinned {
            name: credential.name,
            fingerprints,
        })
    }
}
