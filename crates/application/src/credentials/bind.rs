//! Use case: bind a credential to its destination, or let `cred exec` use it again.

use rustymem_domain::{
    Binding, CommandLine, Credential, CredentialName, Host, SecretAction, SecretRequest,
    SecretState, Username,
};

use super::{SecretGate, find_existing};
use crate::error::AppError;
use crate::ports::{Clock, CredentialRepository, UnitOfWork};
use crate::transaction::in_transaction;

/// Turns the binding of one credential on or off (decision 0022).
pub struct BindCredential<'a> {
    credentials: &'a dyn CredentialRepository,
    gate: &'a SecretGate<'a>,
    clock: &'a dyn Clock,
    work: &'a dyn UnitOfWork,
}

impl<'a> BindCredential<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        gate: &'a SecretGate<'a>,
        clock: &'a dyn Clock,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        Self {
            credentials,
            gate,
            clock,
            work,
        }
    }

    /// Binding needs a stored host and asks nobody, except an assistant binding a credential
    /// that has a secret (it would choose where the secret goes); unbinding always asks the
    /// owner, so an assistant cannot free a secret it was kept away from. The owner is asked
    /// outside the transaction; the write then refuses a credential changed meanwhile.
    pub fn execute(
        &self,
        name: &str,
        binding: Binding,
        from_agent: bool,
    ) -> Result<Credential, AppError> {
        let name = CredentialName::new(name)?;
        let decided = find_existing(self.credentials, &name)?;
        if decided.binding == binding {
            return Ok(decided);
        }
        let asks =
            binding == Binding::Open || (from_agent && decided.secret == SecretState::Stored);
        if asks {
            // Binding names the destination the secret will be tied to.
            let command = (binding == Binding::Bound).then(|| destination(&decided));
            self.gate.admit(SecretRequest {
                action: request_action(binding),
                credential: Some(name.clone()),
                command,
            })?;
        }
        in_transaction(self.work, || {
            let mut credential = find_existing(self.credentials, &name)?;
            if credential != decided {
                return Err(AppError::Conflict);
            }
            match binding {
                Binding::Bound => credential.bind()?,
                Binding::Open => credential.binding = Binding::Open,
            }
            credential.updated = self.clock.now();
            self.credentials.upsert(&credential)?;
            Ok(credential)
        })
    }
}

/// The destination a binding ties the secret to, for the question.
fn destination(credential: &Credential) -> CommandLine {
    let field = |value: Option<&str>| value.unwrap_or("none").to_owned();
    let port = credential
        .port
        .map_or_else(|| "none".to_owned(), |port| port.get().to_string());
    CommandLine::from_text(&format!(
        "bind to {} host {} port {port} user {}",
        credential.kind.as_str(),
        field(credential.host.as_ref().map(Host::as_str)),
        field(credential.username.as_ref().map(Username::as_str)),
    ))
}

/// What the owner is asked about: freeing the secret, or an assistant binding it.
fn request_action(binding: Binding) -> SecretAction {
    match binding {
        Binding::Open => SecretAction::Unbind,
        Binding::Bound => SecretAction::Manage,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::credentials::fakes::Shelf;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::Refusal;
    use crate::views::Approval;

    #[test]
    fn binding_asks_nobody_and_needs_a_host() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let world = GateWorld::confirming(Approval::Denied);
        let gate = world.gate();
        let bound = BindCredential::new(&shelf, &gate, &world, &shelf)
            .execute("box", Binding::Bound, false)
            .unwrap();
        assert_eq!(bound.binding, Binding::Bound);
        assert_eq!(shelf.stored().binding, Binding::Bound);
        assert_eq!(world.asked.get(), 0);
        let hostless = Shelf::with_host(None);
        let refused = BindCredential::new(&hostless, &gate, &world, &hostless).execute(
            "box",
            Binding::Bound,
            false,
        );
        assert!(matches!(refused, Err(AppError::Invalid(_))));
    }

    #[test]
    fn unbinding_asks_the_owner_even_with_approvals_off() {
        let shelf = Shelf::bound();
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        let refused =
            BindCredential::new(&shelf, &gate, &world, &shelf).execute("box", Binding::Open, false);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(shelf.stored().binding, Binding::Bound);
        assert_eq!(world.outcomes(), ["denied"]);
        let yes = GateWorld::new(Approval::Granted);
        let gate = yes.gate();
        BindCredential::new(&shelf, &gate, &yes, &shelf)
            .execute("box", Binding::Open, false)
            .unwrap();
        assert_eq!(shelf.stored().binding, Binding::Open);
    }

    #[test]
    fn an_assistant_binding_a_stored_secret_needs_the_owner() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        let refused =
            BindCredential::new(&shelf, &gate, &world, &shelf).execute("box", Binding::Bound, true);
        assert!(matches!(refused, Err(AppError::NotApproved(_))));
        assert_eq!(shelf.stored().binding, Binding::Open);
        assert_eq!(world.outcomes(), ["denied"]);
        // The question names where the secret would be tied, never a bare `?`.
        let asked = world.log.borrow()[0].request.command.clone().unwrap();
        assert_eq!(
            asked.as_str(),
            "bind to ssh host 10.0.0.5 port 2222 user root"
        );
    }

    #[test]
    fn a_credential_changed_after_the_decision_is_not_overwritten() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        shelf.raced.set(true);
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let raced = BindCredential::new(&shelf, &gate, &world, &shelf).execute(
            "box",
            Binding::Bound,
            false,
        );
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert_eq!(shelf.stored().note.unwrap().as_str(), "changed");
        assert_eq!(shelf.stored().binding, Binding::Open);
    }
}
