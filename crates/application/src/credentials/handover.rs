//! Use case: give every stored secret to the build that replaces this one (decision 0024), and
//! hand the seal over with them (decision 0025).

use std::path::Path;

use rustymem_domain::{
    CommandLine, CredentialName, SecretAction, SecretRequest, SecretState, SecretValue,
};

use super::SecretGate;
use crate::error::AppError;
use crate::ports::{CredentialRepository, IntegrityGuard, SecretReceiver, SecretVault};
use crate::views::{HandedOver, Integrity};

/// The ports of a handover.
pub struct HandoverPorts<'a> {
    pub credentials: &'a dyn CredentialRepository,
    pub secrets: &'a dyn SecretVault,
    /// A vault of its own that keeps a copy of each secret until the new build confirmed it,
    /// so a handover cut short loses nothing; the next one puts such a copy back.
    pub hold: &'a dyn SecretVault,
    pub receiver: &'a dyn SecretReceiver,
    pub integrity: &'a dyn IntegrityGuard,
}

/// Moves secrets from this build to another one, so the system's secret store ties each secret
/// to the exact new binary instead of a signing identity.
pub struct HandOverSecrets<'a> {
    ports: HandoverPorts<'a>,
    gate: &'a SecretGate<'a>,
}

impl<'a> HandOverSecrets<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(ports: HandoverPorts<'a>, gate: &'a SecretGate<'a>) -> Self {
        Self { ports, gate }
    }

    /// Asks the owner once, naming the binary, then gives it each stored secret (only `names`
    /// when some are given). A full handover (no names) also releases the seal, so it asks even
    /// with no secret when the database is sealed. A secret the new build cannot take, or one
    /// marked as stored that the keychain does not have, makes it fail with
    /// `HandoverIncomplete`, and the seal stays.
    pub fn execute(&self, binary: &Path, names: &[String]) -> Result<HandedOver, AppError> {
        let wanted = names
            .iter()
            .map(|name| CredentialName::new(name))
            .collect::<Result<Vec<_>, _>>()?;
        let stored = self.stored(&wanted)?;
        let sealed = wanted.is_empty() && self.ports.integrity.integrity()? != Integrity::Unsealed;
        if stored.is_empty() && !sealed {
            return Ok(HandedOver::default());
        }
        self.gate.admit(SecretRequest {
            action: SecretAction::Handover,
            credential: None,
            command: Some(CommandLine::from_text(&binary.display().to_string())),
        })?;
        self.recover_held(&stored)?;
        let mut outcome = HandedOver::default();
        let mut left = Vec::new();
        for name in stored {
            match self.ports.secrets.read(&name)? {
                Some(secret) if self.give(binary, &name, &secret)? => outcome.moved.push(name),
                _ => left.push(name.as_str().to_owned()),
            }
        }
        if !left.is_empty() {
            return Err(AppError::HandoverIncomplete {
                moved: outcome.moved.len(),
                left,
            });
        }
        if sealed {
            self.ports.integrity.release()?;
            outcome.released = true;
        }
        Ok(outcome)
    }

    // The credentials marked as having a secret, only the wanted ones when some are named.
    fn stored(&self, wanted: &[CredentialName]) -> Result<Vec<CredentialName>, AppError> {
        Ok(self
            .ports
            .credentials
            .list(None)?
            .into_iter()
            .filter(|credential| credential.secret == SecretState::Stored)
            .map(|credential| credential.name)
            .filter(|name| wanted.is_empty() || wanted.contains(name))
            .collect())
    }

    // Puts back the copy an interrupted handover kept, when this build lost the secret; a
    // copy whose secret is here, or that cannot be checked, stays for the owner to look at.
    fn recover_held(&self, stored: &[CredentialName]) -> Result<(), AppError> {
        for name in stored {
            let Some(copy) = self.ports.hold.read(name)? else {
                continue;
            };
            if let Ok(None) = self.ports.secrets.read(name) {
                self.ports.secrets.store(name, &copy)?;
                self.ports.hold.delete(name)?;
            }
        }
        Ok(())
    }

    // Keeps a copy, deletes our item, lets the new build store the secret and stores it back if
    // it could not; whether the new build took it. The copy goes only once the secret is safe
    // with one of the two builds, so a cut between the steps loses nothing.
    fn give(
        &self,
        binary: &Path,
        name: &CredentialName,
        secret: &SecretValue,
    ) -> Result<bool, AppError> {
        self.ports.hold.store(name, secret)?;
        if self.ports.secrets.delete(name).is_err() {
            self.ports.hold.delete(name)?;
            return Ok(false);
        }
        let taken = self.ports.receiver.receive(binary, name, secret).is_ok();
        if !taken {
            self.ports.secrets.store(name, secret)?;
        }
        self.ports.hold.delete(name)?;
        Ok(taken)
    }
}

#[cfg(test)]
mod tests;
