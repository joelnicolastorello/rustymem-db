//! Use case: change one setting.

use rustymem_domain::{
    CommandLine, RevealConfirm, SecretAction, SecretRequest, SettingKey, Settings,
};

use crate::credentials::SecretGate;
use crate::error::AppError;
use crate::ports::{SettingsRepository, UnitOfWork};
use crate::transaction::in_transaction;

/// Validates and saves one setting; a change that weakens a rule needs an approval.
pub struct ChangeSetting<'a> {
    settings: &'a dyn SettingsRepository,
    gate: &'a SecretGate<'a>,
    work: &'a dyn UnitOfWork,
}

impl<'a> ChangeSetting<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        settings: &'a dyn SettingsRepository,
        gate: &'a SecretGate<'a>,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        Self {
            settings,
            gate,
            work,
        }
    }

    /// Parses the key and value, asks first when the change weakens a rule (approvals off,
    /// `cred exec` back on, a longer approval window), then saves only if the settings are
    /// still the ones the decision was made on.
    pub fn execute(&self, key: &str, value: &str) -> Result<Settings, AppError> {
        let key = SettingKey::parse(key)?;
        let current = self.settings.load()?;
        let changed = current.with(key, value)?;
        if let Some(action) = weakening(&current, &changed) {
            // The window question says both values; the others are one switch each.
            let command = (action == SecretAction::WidenWindow).then(|| {
                CommandLine::from_text(&format!(
                    "{} to {} minutes",
                    current.approval_window.minutes(),
                    changed.approval_window.minutes()
                ))
            });
            self.gate.admit(SecretRequest {
                action,
                credential: None,
                command,
            })?;
        }
        in_transaction(self.work, || {
            if self.settings.load()? != current {
                return Err(AppError::Conflict);
            }
            self.settings.store(key, &changed)
        })?;
        Ok(changed)
    }
}

// The request a change needs, when it weakens a rule.
fn weakening(current: &Settings, changed: &Settings) -> Option<SecretAction> {
    if current.reveal_confirm == RevealConfirm::On && changed.reveal_confirm == RevealConfirm::Off {
        Some(SecretAction::DisableConfirm)
    } else if !current.exec && changed.exec {
        Some(SecretAction::EnableExec)
    } else if changed.approval_window > current.approval_window {
        Some(SecretAction::WidenWindow)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use rustymem_domain::RevealConfirm;

    use super::*;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::Refusal;
    use crate::views::Approval;

    #[test]
    fn turning_approvals_on_needs_no_approval() {
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        ChangeSetting::new(&world, &gate, &world)
            .execute("reveal-confirm", "on")
            .unwrap();
        assert_eq!(world.settings.borrow().reveal_confirm, RevealConfirm::On);
        assert_eq!(world.asked.get(), 0);
    }

    #[test]
    fn turning_approvals_off_needs_a_yes() {
        let refused = GateWorld::confirming(Approval::Denied);
        let gate = refused.gate();
        let result = ChangeSetting::new(&refused, &gate, &refused).execute("reveal-confirm", "off");
        assert!(matches!(
            result,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(refused.settings.borrow().reveal_confirm, RevealConfirm::On);

        let allowed = GateWorld::confirming(Approval::Granted);
        let gate = allowed.gate();
        ChangeSetting::new(&allowed, &gate, &allowed)
            .execute("reveal-confirm", "off")
            .unwrap();
        assert_eq!(allowed.settings.borrow().reveal_confirm, RevealConfirm::Off);
        assert_eq!(allowed.outcomes(), ["approved"]);
    }

    #[test]
    fn settings_changed_while_the_owner_decided_are_a_conflict() {
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let other = world
            .settings
            .borrow()
            .with(SettingKey::Exec, "off")
            .unwrap();
        *world.meanwhile.borrow_mut() = Some(other);
        let raced = ChangeSetting::new(&world, &gate, &world).execute("approval-window", "5");
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert!(!world.settings.borrow().exec);
        assert_eq!(world.settings.borrow().approval_window.minutes(), 0);
        // The question said both windows.
        let asked = world.log.borrow()[0].request.command.clone().unwrap();
        assert_eq!(asked.as_str(), "0 to 5 minutes");
    }
}
