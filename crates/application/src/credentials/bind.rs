//! Use case: bind a credential to its destination, or let `cred exec` use it again.

use rustymem_domain::{Binding, Credential, CredentialName, SecretAction, SecretRequest};

use super::{SecretGate, find_existing};
use crate::error::AppError;
use crate::ports::{Clock, CredentialRepository};

/// Turns the binding of one credential on or off (decision 0022).
pub struct BindCredential<'a> {
    credentials: &'a dyn CredentialRepository,
    gate: &'a SecretGate<'a>,
    clock: &'a dyn Clock,
}

impl<'a> BindCredential<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        gate: &'a SecretGate<'a>,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            credentials,
            gate,
            clock,
        }
    }

    /// Binding needs a stored host and asks nobody; unbinding always asks the owner, so an
    /// assistant cannot free a secret it was kept away from.
    pub fn execute(&self, name: &str, binding: Binding) -> Result<Credential, AppError> {
        let mut credential = find_existing(self.credentials, &CredentialName::new(name)?)?;
        if credential.binding == binding {
            return Ok(credential);
        }
        match binding {
            Binding::Bound => credential.bind()?,
            Binding::Open => {
                self.gate.admit(SecretRequest {
                    action: SecretAction::Unbind,
                    credential: Some(credential.name.clone()),
                    command: None,
                })?;
                credential.binding = Binding::Open;
            }
        }
        credential.updated = self.clock.now();
        self.credentials.upsert(&credential)?;
        Ok(credential)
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
        let bound = BindCredential::new(&shelf, &gate, &world)
            .execute("box", Binding::Bound)
            .unwrap();
        assert_eq!(bound.binding, Binding::Bound);
        assert_eq!(shelf.stored().binding, Binding::Bound);
        assert_eq!(world.asked.get(), 0);
        let hostless = Shelf::with_host(None);
        let refused = BindCredential::new(&hostless, &gate, &world).execute("box", Binding::Bound);
        assert!(matches!(refused, Err(AppError::Invalid(_))));
    }

    #[test]
    fn unbinding_asks_the_owner_even_with_approvals_off() {
        let shelf = Shelf::bound();
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        let refused = BindCredential::new(&shelf, &gate, &world).execute("box", Binding::Open);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(shelf.stored().binding, Binding::Bound);
        assert_eq!(world.outcomes(), ["denied"]);
        let yes = GateWorld::new(Approval::Granted);
        let gate = yes.gate();
        BindCredential::new(&shelf, &gate, &yes)
            .execute("box", Binding::Open)
            .unwrap();
        assert_eq!(shelf.stored().binding, Binding::Open);
    }
}
