//! Use case: give every stored secret to the build that replaces this one (decision 0024), and
//! hand the seal over with them (decision 0025), one versioned entry at a time (decision 0029).

use std::path::Path;

use rustymem_domain::{CommandLine, CredentialName, SecretAction, SecretRequest, SecretState};

use super::SecretGate;
use crate::error::AppError;
use crate::ports::{
    CredentialRepository, CredentialSecrets, IntegrityGuard, SecretReceiver, UnitOfWork,
};
use crate::transaction::in_transaction;
use crate::vault::{BuildId, SecretSlot, conclude};
use crate::views::{HandedOver, Integrity};

/// The ports of a handover.
pub struct HandoverPorts<'a> {
    pub credentials: &'a dyn CredentialRepository,
    pub secrets: &'a dyn CredentialSecrets,
    pub receiver: &'a dyn SecretReceiver,
    pub integrity: &'a dyn IntegrityGuard,
    pub work: &'a dyn UnitOfWork,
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

    /// Asks the owner once, naming the binary, then gives it each stored secret it does not hold
    /// yet (only `names` when some are given): the new build writes a new version, which becomes
    /// current in this database, and only then does this build's entry go. A run cut short is
    /// resumed by the next one, which skips what the new build already holds. A full handover
    /// (no names) also releases the seal once every stored secret is with the new build, so it
    /// asks even with nothing to move when the database is sealed; anything left makes it fail
    /// with `HandoverIncomplete`, and the seal stays.
    pub fn execute(&self, binary: &Path, names: &[String]) -> Result<HandedOver, AppError> {
        let target = Target::Build(self.ports.receiver.identify(binary)?);
        self.run(binary, names, &target)
    }

    /// The way back to rustymem 0.8 (decision 0029): like [`Self::execute`], but the older build
    /// at `binary` keeps each secret in the shared service, and this database then reads it from
    /// there; together with the database copy taken before the upgrade it undoes the move.
    pub fn back_to_shared(&self, binary: &Path, names: &[String]) -> Result<HandedOver, AppError> {
        self.run(binary, names, &Target::Shared)
    }

    // One handover to a target.
    fn run(
        &self,
        binary: &Path,
        names: &[String],
        target: &Target,
    ) -> Result<HandedOver, AppError> {
        let wanted = names
            .iter()
            .map(|name| CredentialName::new(name))
            .collect::<Result<Vec<_>, _>>()?;
        let sealed = wanted.is_empty() && self.ports.integrity.integrity()? != Integrity::Unsealed;
        if self.waiting(&wanted, target)?.is_empty() && !sealed {
            return Ok(HandedOver::default());
        }
        self.gate.admit(SecretRequest {
            action: SecretAction::Handover,
            credential: None,
            command: Some(CommandLine::from_text(&binary.display().to_string())),
        })?;
        // The inventory is taken again after the owner answered, and once more at the end.
        let mut outcome = HandedOver::default();
        for name in self.waiting(&wanted, target)? {
            if self.give(binary, &name, target) {
                outcome.moved.push(name);
            }
        }
        let left: Vec<String> = self
            .waiting(&wanted, target)?
            .iter()
            .map(|name| name.as_str().to_owned())
            .collect();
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

    // The credentials marked as having a secret that the target build does not hold yet, only
    // the wanted ones when some are named.
    fn waiting(
        &self,
        wanted: &[CredentialName],
        target: &Target,
    ) -> Result<Vec<CredentialName>, AppError> {
        let mut waiting = Vec::new();
        for credential in self.ports.credentials.list(None)? {
            let named = wanted.is_empty() || wanted.contains(&credential.name);
            if credential.secret != SecretState::Stored || !named {
                continue;
            }
            let held = match (self.ports.secrets.current(&credential.name)?, target) {
                (SecretSlot::Version { holder, .. }, Target::Build(build)) => {
                    holder.as_ref() == Some(build)
                }
                (slot, Target::Shared) => slot == SecretSlot::Shared,
                (SecretSlot::Shared, Target::Build(_)) => false,
            };
            if !held {
                waiting.push(credential.name);
            }
        }
        Ok(waiting)
    }

    // Reads the current secret and its slot under the write lock and lets the target build keep
    // it; this database then points at the new place only if the slot is still the one read, so
    // a rotation meanwhile is never undone. Whether the target now holds it.
    fn give(&self, binary: &Path, name: &CredentialName, target: &Target) -> bool {
        let secrets = self.ports.secrets;
        let read = in_transaction(self.ports.work, || {
            Ok((secrets.current(name)?, secrets.read(name)?))
        });
        let Ok((slot, Some(secret))) = read else {
            return false;
        };
        let Target::Build(build) = target else {
            let given = self
                .ports
                .receiver
                .receive(binary, name, None, &secret)
                .and_then(|()| {
                    in_transaction(self.ports.work, || {
                        if secrets.current(name)? == slot {
                            secrets.retire(name)
                        } else {
                            Err(AppError::Conflict)
                        }
                    })
                });
            return conclude(secrets, &[], given).is_ok();
        };
        let Ok(mut staged) = secrets.reserve(name) else {
            return false;
        };
        staged.holder = Some(build.clone());
        staged.replaces = Some(slot);
        let given = self
            .ports
            .receiver
            .receive(binary, name, Some(&staged.address), &secret)
            .and_then(|()| in_transaction(self.ports.work, || secrets.adopt(&staged)));
        conclude(secrets, std::slice::from_ref(&staged), given).is_ok()
    }
}

/// Where a handover puts the secrets.
enum Target {
    /// Versions written by the build with this id.
    Build(BuildId),
    /// The shared service of rustymem 0.8 and older.
    Shared,
}

#[cfg(test)]
mod tests;
