//! Use case: run one command on a credential's own host over ssh.

use std::ffi::OsString;

use rustymem_domain::{Binding, CommandLine, CredentialName, DomainError, Field, Reason};

use super::{RevealSecret, SecretGate, find_existing};
use crate::error::{AppError, Refusal};
use crate::ports::{CredentialRepository, SecretReader, SshConnector};
use crate::views::SshTarget;

/// What `rustymem ssh` receives.
#[derive(Debug, Clone)]
pub struct SshInput {
    pub name: String,
    /// The command to run on the host, with its arguments.
    pub command: Vec<OsString>,
    /// Refuse a credential that is not bound (the caller is a sandboxed assistant).
    pub only_bound: bool,
}

/// Logs in to the stored host, port and user only; the caller chooses the remote command, never
/// the program, the options or the destination.
pub struct SshWithSecret<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretReader,
    connector: &'a dyn SshConnector,
    gate: &'a SecretGate<'a>,
}

impl<'a> SshWithSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretReader,
        connector: &'a dyn SshConnector,
        gate: &'a SecretGate<'a>,
    ) -> Self {
        Self {
            credentials,
            secrets,
            connector,
            gate,
        }
    }

    /// Runs the command and returns its exit code.
    pub fn execute(&self, input: &SshInput) -> Result<u8, AppError> {
        if input.command.is_empty() {
            return Err(DomainError::new(Field::Program, Reason::Empty).into());
        }
        let credential = find_existing(self.credentials, &CredentialName::new(&input.name)?)?;
        if input.only_bound && credential.binding != Binding::Bound {
            return Err(AppError::NotApproved(Refusal::Unbound));
        }
        let Some(host) = credential.host.clone() else {
            return Err(DomainError::new(Field::Host, Reason::Empty).into());
        };
        let target = SshTarget {
            host,
            port: credential.port,
            username: credential.username.clone(),
            host_keys: credential.host_keys.clone(),
        };
        let label = shown(&target, &input.command);
        let secret = RevealSecret::new(self.credentials, self.secrets, self.gate)
            .for_ssh(&credential, label)?;
        self.connector.run(&target, &input.command, &secret)
    }
}

/// The login and command as the question and the log show them: `ssh user@host:port command`.
fn shown(target: &SshTarget, command: &[OsString]) -> CommandLine {
    let user = target
        .username
        .as_ref()
        .map_or_else(String::new, |name| format!("{}@", name.as_str()));
    let port = target
        .port
        .map_or_else(String::new, |port| format!(":{}", port.get()));
    let destination = format!("{user}{}{port}", target.host.as_str());
    let words: Vec<String> = command
        .iter()
        .map(|part| part.to_string_lossy().into_owned())
        .collect();
    let parts = ["ssh", destination.as_str()]
        .into_iter()
        .chain(words.iter().map(String::as_str));
    CommandLine::from_parts(parts)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fakes::Shelf;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::Refusal;
    use crate::views::Approval;

    fn input(command: &[&str]) -> SshInput {
        SshInput {
            name: "box".to_owned(),
            command: command.iter().map(OsString::from).collect(),
            only_bound: false,
        }
    }

    #[test]
    fn through_the_agent_only_a_bound_credential_logs_in() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let mut sandboxed = input(&["ls"]);
        sandboxed.only_bound = true;
        let refused = SshWithSecret::new(&shelf, &shelf, &shelf, &gate).execute(&sandboxed);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Unbound))
        ));
        assert!(shelf.ran.borrow().is_empty());
        let bound = Shelf::bound();
        SshWithSecret::new(&bound, &bound, &bound, &gate)
            .execute(&sandboxed)
            .unwrap();
        assert_eq!(bound.ran.borrow().len(), 1);
    }

    #[test]
    fn the_stored_destination_gets_the_secret_and_the_log_names_it() {
        let shelf = Shelf::bound();
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        let code = SshWithSecret::new(&shelf, &shelf, &shelf, &gate)
            .execute(&input(&["uptime", "-p"]))
            .unwrap();
        assert_eq!(code, 3);
        let ran = shelf.ran.borrow();
        assert_eq!(ran[0], ("10.0.0.5".to_owned(), 2, "p4ss".to_owned()));
        let logged = world.log.borrow();
        assert_eq!(logged[0].request.action.as_str(), "ssh");
        let command = logged[0].request.command.as_ref().unwrap();
        assert_eq!(
            command.as_str(),
            "ssh root@10.0.0.5:2222 [2 more words not logged]"
        );
    }

    #[test]
    fn no_command_or_no_host_runs_nothing() {
        let shelf = Shelf::with_host(None);
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let use_case = SshWithSecret::new(&shelf, &shelf, &shelf, &gate);
        assert!(matches!(
            use_case.execute(&input(&["ls"])),
            Err(AppError::Invalid(_))
        ));
        assert!(matches!(
            use_case.execute(&input(&[])),
            Err(AppError::Invalid(_))
        ));
        assert!(shelf.ran.borrow().is_empty());
        assert!(world.log.borrow().is_empty());
    }

    #[test]
    fn with_approvals_on_a_refusal_runs_nothing() {
        let shelf = Shelf::bound();
        let world = GateWorld::confirming(Approval::Denied);
        let gate = world.gate();
        let refused = SshWithSecret::new(&shelf, &shelf, &shelf, &gate).execute(&input(&["ls"]));
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert!(shelf.ran.borrow().is_empty());
    }
}
