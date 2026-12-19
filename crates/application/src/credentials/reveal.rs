//! Use case: hand out one secret, through the gate.

use rustymem_domain::{
    CommandLine, CredentialName, SecretAction, SecretRequest, SecretState, SecretValue,
};

use super::SecretGate;
use super::find_existing;
use crate::error::{AppError, Entity, Refusal};
use crate::ports::{CredentialRepository, SecretVault};
use crate::views::Screen;

/// Reads one secret from the keychain after the gate lets the request through.
pub struct RevealSecret<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
    gate: &'a SecretGate<'a>,
}

impl<'a> RevealSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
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
        self.release(name, SecretAction::Reveal, None)
    }

    /// The secret for `cred exec`, naming the command in the question and the log.
    pub(crate) fn for_command(
        &self,
        name: &str,
        command: CommandLine,
    ) -> Result<SecretValue, AppError> {
        self.release(name, SecretAction::Exec, Some(command))
    }

    /// The secret for `rustymem ssh`, naming the login and command in the question and the log.
    pub(crate) fn for_ssh(
        &self,
        name: &str,
        command: CommandLine,
    ) -> Result<SecretValue, AppError> {
        self.release(name, SecretAction::Ssh, Some(command))
    }

    /// The secret for `rustymem http`, naming the method and URL in the question and the log.
    pub(crate) fn for_http(
        &self,
        name: &str,
        command: CommandLine,
    ) -> Result<SecretValue, AppError> {
        self.release(name, SecretAction::Http, Some(command))
    }

    // Checks that a secret is stored before asking, so nobody approves a request that cannot
    // succeed, then asks and reads it.
    fn release(
        &self,
        name: &str,
        action: SecretAction,
        command: Option<CommandLine>,
    ) -> Result<SecretValue, AppError> {
        let credential = find_existing(self.credentials, &CredentialName::new(name)?)?;
        if credential.secret == SecretState::Absent {
            return Err(missing(&credential.name));
        }
        self.gate.admit(SecretRequest {
            action,
            credential: Some(credential.name.clone()),
            command,
        })?;
        self.secrets
            .read(&credential.name)?
            .ok_or_else(|| missing(&credential.name))
    }
}

/// The error for a credential without a stored secret.
fn missing(name: &CredentialName) -> AppError {
    AppError::NotFound {
        entity: Entity::Secret,
        name: name.as_str().to_owned(),
    }
}
