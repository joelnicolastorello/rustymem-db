//! Use case: give every stored secret to the build that replaces this one (decision 0024).

use std::path::Path;

use rustymem_domain::{
    CommandLine, CredentialName, SecretAction, SecretRequest, SecretState, SecretValue,
};

use super::SecretGate;
use crate::error::AppError;
use crate::ports::{CredentialRepository, SecretReceiver, SecretVault};
use crate::views::HandedOver;

/// Moves secrets from this build to another one, so the system's secret store ties each secret
/// to the exact new binary instead of a signing identity.
pub struct HandOverSecrets<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
    receiver: &'a dyn SecretReceiver,
    gate: &'a SecretGate<'a>,
}

impl<'a> HandOverSecrets<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
        receiver: &'a dyn SecretReceiver,
        gate: &'a SecretGate<'a>,
    ) -> Self {
        Self {
            credentials,
            secrets,
            receiver,
            gate,
        }
    }

    /// Asks the owner once, naming the binary, then gives it each stored secret (only `names`
    /// when some are given). This build deletes its own item first, because on macOS another
    /// build may not ("Invalid attempt to change the owner of this item"); a secret the new
    /// build cannot take is stored back here and reported.
    pub fn execute(&self, binary: &Path, names: &[String]) -> Result<HandedOver, AppError> {
        let wanted = names
            .iter()
            .map(|name| CredentialName::new(name))
            .collect::<Result<Vec<_>, _>>()?;
        let stored: Vec<CredentialName> = self
            .credentials
            .list(None)?
            .into_iter()
            .filter(|credential| credential.secret == SecretState::Stored)
            .map(|credential| credential.name)
            .filter(|name| wanted.is_empty() || wanted.contains(name))
            .collect();
        if stored.is_empty() {
            return Ok(HandedOver::default());
        }
        self.gate.admit(SecretRequest {
            action: SecretAction::Handover,
            credential: None,
            command: Some(CommandLine::from_text(&binary.display().to_string())),
        })?;
        let mut outcome = HandedOver::default();
        for name in stored {
            if let Some(secret) = self.secrets.read(&name)? {
                if self.give(binary, &name, &secret)? {
                    outcome.moved.push(name);
                } else {
                    outcome.failed.push(name);
                }
            }
        }
        Ok(outcome)
    }

    // Deletes our item, lets the new build store the secret and stores it back if it could not;
    // whether the new build took it. Failing to store it back is an error: the secret would be
    // gone.
    fn give(
        &self,
        binary: &Path,
        name: &CredentialName,
        secret: &SecretValue,
    ) -> Result<bool, AppError> {
        if self.secrets.delete(name).is_err() {
            return Ok(false);
        }
        if self.receiver.receive(binary, name, secret).is_ok() {
            return Ok(true);
        }
        self.secrets.store(name, secret)?;
        Ok(false)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use rustymem_domain::{CredentialName, SecretValue};

    use super::HandOverSecrets;
    use crate::credentials::fakes::Shelf;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::{AppError, Refusal};
    use crate::ports::SecretReceiver;
    use crate::views::{Approval, HandedOver};

    /// A new build that takes secrets, or refuses all of them.
    struct NewBuild {
        works: bool,
        got: RefCell<Vec<String>>,
    }

    impl SecretReceiver for NewBuild {
        fn receive(
            &self,
            _: &Path,
            name: &CredentialName,
            _: &SecretValue,
        ) -> Result<(), AppError> {
            self.got.borrow_mut().push(name.as_str().to_owned());
            if self.works {
                Ok(())
            } else {
                Err(AppError::SecretStore {
                    detail: "no".to_owned(),
                })
            }
        }
    }

    fn build(works: bool) -> NewBuild {
        NewBuild {
            works,
            got: RefCell::new(Vec::new()),
        }
    }

    #[test]
    fn one_approval_moves_every_stored_secret() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let target = build(true);
        let done = HandOverSecrets::new(&shelf, &shelf, &target, &gate)
            .execute(Path::new("/new/rustymem"), &[])
            .unwrap();
        assert_eq!(done.moved.len(), 1);
        assert_eq!(done.failed, []);
        assert_eq!(gates.outcomes(), ["approved"]);
    }

    #[test]
    fn a_refused_handover_gives_nothing() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let gates = GateWorld::new(Approval::Denied);
        let gate = gates.gate();
        let target = build(true);
        let refused = HandOverSecrets::new(&shelf, &shelf, &target, &gate)
            .execute(Path::new("/new/rustymem"), &[]);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert!(target.got.borrow().is_empty());
    }

    #[test]
    fn a_secret_the_new_build_cannot_take_is_reported_and_other_names_are_skipped() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let gates = GateWorld::new(Approval::Granted);
        let gate = gates.gate();
        let target = build(false);
        let done = HandOverSecrets::new(&shelf, &shelf, &target, &gate)
            .execute(Path::new("/new/rustymem"), &[])
            .unwrap();
        assert_eq!(done.failed.len(), 1);
        let none = HandOverSecrets::new(&shelf, &shelf, &target, &gate)
            .execute(Path::new("/new/rustymem"), &["other".to_owned()])
            .unwrap();
        assert_eq!(none, HandedOver::default());
    }
}
