//! Use case: change one setting.

use rustymem_domain::{RevealConfirm, SecretAction, SecretRequest, SettingKey, Settings};

use crate::credentials::SecretGate;
use crate::error::AppError;
use crate::ports::SettingsRepository;

/// Validates and saves one setting; turning approvals off needs an approval.
pub struct ChangeSetting<'a> {
    settings: &'a dyn SettingsRepository,
    gate: &'a SecretGate<'a>,
}

impl<'a> ChangeSetting<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(settings: &'a dyn SettingsRepository, gate: &'a SecretGate<'a>) -> Self {
        Self { settings, gate }
    }

    /// Parses the key and value, asks first when the change turns approvals off, then saves.
    pub fn execute(&self, key: &str, value: &str) -> Result<Settings, AppError> {
        let key = SettingKey::parse(key)?;
        let current = self.settings.load()?;
        let changed = current.with(key, value)?;
        if current.reveal_confirm == RevealConfirm::On
            && changed.reveal_confirm == RevealConfirm::Off
        {
            self.gate.admit(SecretRequest {
                action: SecretAction::DisableConfirm,
                credential: None,
                command: None,
            })?;
        }
        self.settings.store(key, &changed)?;
        Ok(changed)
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
        ChangeSetting::new(&world, &gate)
            .execute("reveal-confirm", "on")
            .unwrap();
        assert_eq!(world.settings.borrow().reveal_confirm, RevealConfirm::On);
        assert_eq!(world.asked.get(), 0);
    }

    #[test]
    fn turning_approvals_off_needs_a_yes() {
        let refused = GateWorld::confirming(Approval::Denied);
        let gate = refused.gate();
        let result = ChangeSetting::new(&refused, &gate).execute("reveal-confirm", "off");
        assert!(matches!(
            result,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(refused.settings.borrow().reveal_confirm, RevealConfirm::On);

        let allowed = GateWorld::confirming(Approval::Granted);
        let gate = allowed.gate();
        ChangeSetting::new(&allowed, &gate)
            .execute("reveal-confirm", "off")
            .unwrap();
        assert_eq!(allowed.settings.borrow().reveal_confirm, RevealConfirm::Off);
        assert_eq!(allowed.outcomes(), ["approved"]);
    }
}
