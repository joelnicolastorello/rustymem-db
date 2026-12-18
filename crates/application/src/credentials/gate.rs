//! The gate every secret passes through: approval when it is on, and an entry in the log always.

use rustymem_domain::{RevealConfirm, SecretOutcome, SecretRequest, SecretUse};

use crate::error::{AppError, Refusal};
use crate::ports::{Approver, Clock, SecretUseLog, SettingsRepository};
use crate::views::Approval;

/// Decides whether a request for secrets goes through and logs the decision.
pub struct SecretGate<'a> {
    settings: &'a dyn SettingsRepository,
    approver: &'a dyn Approver,
    log: &'a dyn SecretUseLog,
    clock: &'a dyn Clock,
}

impl<'a> SecretGate<'a> {
    /// Wires the gate.
    #[must_use]
    pub fn new(
        settings: &'a dyn SettingsRepository,
        approver: &'a dyn Approver,
        log: &'a dyn SecretUseLog,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            settings,
            approver,
            log,
            clock,
        }
    }

    /// Lets the request through, asking first when approvals are on or the action always asks;
    /// logs it either way. A log that cannot be written stops the request, so nothing is handed
    /// out unrecorded.
    pub(crate) fn admit(&self, request: SecretRequest) -> Result<(), AppError> {
        let asks = request.action.always_asks()
            || self.settings.load()?.reveal_confirm == RevealConfirm::On;
        let outcome = if asks {
            match self.approver.ask(&request) {
                Approval::Granted => SecretOutcome::Approved,
                Approval::Denied => SecretOutcome::Denied,
                Approval::Unavailable => SecretOutcome::NoPrompt,
            }
        } else {
            SecretOutcome::Given
        };
        self.log.record(&SecretUse {
            at: self.clock.now(),
            request,
            outcome,
        })?;
        match outcome {
            SecretOutcome::Given | SecretOutcome::Approved => Ok(()),
            SecretOutcome::Denied => Err(AppError::NotApproved(Refusal::Denied)),
            SecretOutcome::NoPrompt => Err(AppError::NotApproved(Refusal::NoPrompt)),
        }
    }
}

#[cfg(test)]
pub(crate) mod fakes {
    use std::cell::{Cell, RefCell};

    use rustymem_domain::{ResultLimit, SecretRequest, SecretUse, SettingKey, Settings, Timestamp};

    use super::SecretGate;
    use crate::error::AppError;
    use crate::ports::{Approver, Clock, SecretUseLog, SettingsRepository};
    use crate::views::Approval;

    /// Settings, an approver with a fixed answer and a log, all in memory.
    pub(crate) struct GateWorld {
        pub settings: RefCell<Settings>,
        pub answer: Approval,
        pub asked: Cell<u32>,
        pub log: RefCell<Vec<SecretUse>>,
    }

    impl GateWorld {
        /// Approvals off; the approver would answer `answer` if asked.
        pub(crate) fn new(answer: Approval) -> Self {
            let off = Settings::default()
                .with(SettingKey::RevealConfirm, "off")
                .unwrap();
            Self {
                settings: RefCell::new(off),
                answer,
                asked: Cell::new(0),
                log: RefCell::new(Vec::new()),
            }
        }

        /// Approvals on, as in a new installation; the approver answers `answer`.
        pub(crate) fn confirming(answer: Approval) -> Self {
            let world = Self::new(answer);
            *world.settings.borrow_mut() = Settings::default();
            world
        }

        /// The gate over this world.
        pub(crate) fn gate(&self) -> SecretGate<'_> {
            SecretGate::new(self, self, self, self)
        }

        /// The outcomes logged so far, oldest first.
        pub(crate) fn outcomes(&self) -> Vec<&'static str> {
            self.log
                .borrow()
                .iter()
                .map(|entry| entry.outcome.as_str())
                .collect()
        }
    }

    impl SettingsRepository for GateWorld {
        fn load(&self) -> Result<Settings, AppError> {
            Ok(self.settings.borrow().clone())
        }
        fn store(&self, _: SettingKey, settings: &Settings) -> Result<(), AppError> {
            *self.settings.borrow_mut() = settings.clone();
            Ok(())
        }
    }

    impl Approver for GateWorld {
        fn ask(&self, _: &SecretRequest) -> Approval {
            self.asked.set(self.asked.get() + 1);
            self.answer
        }
    }

    impl SecretUseLog for GateWorld {
        fn record(&self, entry: &SecretUse) -> Result<(), AppError> {
            self.log.borrow_mut().push(entry.clone());
            Ok(())
        }
        fn recent(&self, _: ResultLimit) -> Result<Vec<SecretUse>, AppError> {
            Ok(self.log.borrow().iter().rev().cloned().collect())
        }
    }

    impl Clock for GateWorld {
        fn now(&self) -> Timestamp {
            Timestamp::from_unix_seconds(42)
        }
    }
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{CredentialName, SecretAction, SecretRequest};

    use super::fakes::GateWorld;
    use crate::error::{AppError, Refusal};
    use crate::views::Approval;

    fn request() -> SecretRequest {
        SecretRequest {
            action: SecretAction::Reveal,
            credential: Some(CredentialName::new("box").unwrap()),
            command: None,
        }
    }

    fn exec_request() -> SecretRequest {
        SecretRequest {
            action: SecretAction::Exec,
            ..request()
        }
    }

    #[test]
    fn with_approvals_off_a_program_gets_it_unasked_and_the_use_is_logged() {
        let world = GateWorld::new(Approval::Denied);
        world.gate().admit(exec_request()).unwrap();
        assert_eq!(world.asked.get(), 0);
        assert_eq!(world.outcomes(), ["given"]);
        assert_eq!(world.log.borrow()[0].at.unix_seconds(), 42);
    }

    #[test]
    fn printing_a_secret_asks_the_owner_even_with_approvals_off() {
        let world = GateWorld::new(Approval::Denied);
        let refused = world.gate().admit(request());
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(world.asked.get(), 1);
        assert_eq!(world.outcomes(), ["denied"]);
    }

    #[test]
    fn with_approvals_on_each_answer_is_logged_and_only_a_yes_passes() {
        let yes = GateWorld::confirming(Approval::Granted);
        yes.gate().admit(request()).unwrap();
        assert_eq!(yes.outcomes(), ["approved"]);

        let no = GateWorld::confirming(Approval::Denied);
        let refused = no.gate().admit(request());
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert_eq!(no.outcomes(), ["denied"]);

        let nobody = GateWorld::confirming(Approval::Unavailable);
        let refused = nobody.gate().admit(request());
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::NoPrompt))
        ));
        assert_eq!(nobody.outcomes(), ["no-prompt"]);
    }
}
