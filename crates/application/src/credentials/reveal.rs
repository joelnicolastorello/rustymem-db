//! Use case: hand out one secret, through the gate.

use rustymem_domain::{
    CommandLine, Credential, CredentialName, SecretAction, SecretRequest, SecretState, SecretValue,
};

use super::SecretGate;
use super::find_existing;
use crate::error::{AppError, Entity, Refusal};
use crate::ports::{CredentialRepository, SecretReader};
use crate::views::Screen;

/// Reads one secret from the keychain after the gate lets the request through.
pub struct RevealSecret<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretReader,
    gate: &'a SecretGate<'a>,
}

impl<'a> RevealSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretReader,
        gate: &'a SecretGate<'a>,
    ) -> Self {
        Self {
            credentials,
            secrets,
            gate,
        }
    }

    /// The secret for `cred show --reveal`: only to a terminal, where a person reads it, and
    /// only after the owner approves; an assistant reads a pipe, so it never gets one this way.
    pub fn execute(&self, name: &str, screen: Screen) -> Result<SecretValue, AppError> {
        if screen == Screen::Captured {
            return Err(AppError::NotApproved(Refusal::NotTerminal));
        }
        let credential = find_existing(self.credentials, &CredentialName::new(name)?)?;
        self.release(&credential, SecretAction::Reveal, None)
    }

    /// The secret for `cred exec`, naming the command in the question and the log.
    pub(crate) fn for_command(
        &self,
        credential: &Credential,
        command: CommandLine,
    ) -> Result<SecretValue, AppError> {
        self.release(credential, SecretAction::Exec, Some(command))
    }

    /// The secret for `rustymem ssh`, naming the login and command in the question and the log.
    pub(crate) fn for_ssh(
        &self,
        credential: &Credential,
        command: CommandLine,
    ) -> Result<SecretValue, AppError> {
        self.release(credential, SecretAction::Ssh, Some(command))
    }

    /// The secret for `rustymem http`, naming the method and URL in the question and the log.
    pub(crate) fn for_http(
        &self,
        credential: &Credential,
        command: CommandLine,
    ) -> Result<SecretValue, AppError> {
        self.release(credential, SecretAction::Http, Some(command))
    }

    // Checks that a secret is stored before asking, so nobody approves a request that cannot
    // succeed, then asks; a credential changed while the owner decided (another destination,
    // binding or secret, even the same secret again: each one is a new version) is a conflict.
    fn release(
        &self,
        credential: &Credential,
        action: SecretAction,
        command: Option<CommandLine>,
    ) -> Result<SecretValue, AppError> {
        if credential.secret == SecretState::Absent {
            return Err(missing(&credential.name));
        }
        let slot = self.secrets.current(&credential.name)?;
        let unchanged = || {
            let same = self.credentials.find(&credential.name)?.as_ref() == Some(credential)
                && self.secrets.current(&credential.name)? == slot;
            if same {
                Ok(())
            } else {
                Err(AppError::Conflict)
            }
        };
        let admission = self.gate.admit_while(
            SecretRequest {
                action,
                credential: Some(credential.name.clone()),
                command,
            },
            &unchanged,
        )?;
        // The last checks and the keychain read share the write lock every credential and
        // settings write holds, so neither a rotation nor a stricter policy slips in between.
        self.gate.locked(|| {
            unchanged()?;
            self.gate.recheck(admission, &credential.name)?;
            self.secrets
                .read(&credential.name)?
                .ok_or_else(|| missing(&credential.name))
        })
    }
}

/// The error for a credential without a stored secret.
fn missing(name: &CredentialName) -> AppError {
    AppError::NotFound {
        entity: Entity::Secret,
        name: name.as_str().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use rustymem_domain::{CommandLine, SecretValue};

    use super::*;
    use crate::credentials::fakes::Shelf;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::Refusal;
    use crate::vault::SecretSlot;
    use crate::views::Approval;

    /// A keychain that notes whether it was read inside the gate's transaction.
    struct Watched<'w> {
        world: &'w GateWorld,
        read_locked: Cell<Option<bool>>,
    }

    impl SecretReader for Watched<'_> {
        fn read(&self, _: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            self.read_locked.set(Some(self.world.inside.get()));
            Ok(Some(SecretValue::new("p4ss").unwrap()))
        }
        fn current(&self, _: &CredentialName) -> Result<SecretSlot, AppError> {
            Ok(SecretSlot::Shared)
        }
    }

    #[test]
    fn the_last_check_and_the_keychain_read_hold_the_write_lock() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let vault = Watched {
            world: &world,
            read_locked: Cell::new(None),
        };
        let secret = RevealSecret::new(&shelf, &vault, &gate)
            .for_command(&shelf.stored(), CommandLine::from_parts(["psql"]))
            .unwrap();
        assert_eq!(secret.expose(), "p4ss");
        assert_eq!(vault.read_locked.get(), Some(true));
    }

    #[test]
    fn exec_turned_off_while_the_request_was_decided_stops_the_read() {
        use rustymem_domain::{SettingKey, Settings};
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let world = GateWorld::new(Approval::Granted);
        let off = Settings::default().with(SettingKey::Exec, "off").unwrap();
        *world.meanwhile.borrow_mut() = Some(off);
        let gate = world.gate();
        let refused = RevealSecret::new(&shelf, &shelf, &gate)
            .for_command(&shelf.stored(), CommandLine::from_parts(["psql"]));
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::ExecOff))
        ));
    }

    #[test]
    fn approvals_turned_on_after_a_request_went_through_unasked_is_a_conflict() {
        use rustymem_domain::Settings;
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let world = GateWorld::new(Approval::Granted);
        *world.meanwhile.borrow_mut() = Some(Settings::default());
        let gate = world.gate();
        let raced = RevealSecret::new(&shelf, &shelf, &gate)
            .for_command(&shelf.stored(), CommandLine::from_parts(["psql"]));
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert_eq!(world.asked.get(), 0);
    }

    /// A reader whose secret is stored again, with the same value, at its second look.
    struct Restored<'v> {
        versions: &'v crate::vault::fakes::Versions,
        looks: Cell<u32>,
    }

    impl SecretReader for Restored<'_> {
        fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            self.versions.read(name)
        }
        fn current(&self, name: &CredentialName) -> Result<SecretSlot, AppError> {
            use crate::ports::CredentialSecrets;
            self.looks.set(self.looks.get() + 1);
            if self.looks.get() == 2 {
                let again = self.versions.stage(name, &SecretValue::new("p4ss")?)?;
                self.versions.adopt(&again)?;
            }
            self.versions.current(name)
        }
    }

    #[test]
    fn the_same_secret_stored_again_while_the_owner_decided_is_a_conflict() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let versions = crate::vault::fakes::Versions::default();
        versions.share("box", "p4ss");
        let world = GateWorld::confirming(Approval::Granted);
        let gate = world.gate();
        let reader = Restored {
            versions: &versions,
            looks: Cell::new(0),
        };
        let raced = RevealSecret::new(&shelf, &reader, &gate)
            .for_command(&shelf.stored(), CommandLine::from_parts(["psql"]));
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert_eq!(world.asked.get(), 1);
    }
}
