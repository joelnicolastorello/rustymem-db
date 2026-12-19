//! The gate every secret passes through: approval when it is on, and an entry in the log always.

use rustymem_domain::{
    RevealConfirm, SecretAction, SecretOutcome, SecretRequest, SecretUse, Settings, Timestamp,
};

use crate::error::{AppError, Refusal};
use crate::ports::{
    ApprovalGrants, Approver, Clock, IntegrityGuard, SecretUseLog, SettingsRepository,
};
use crate::views::{Approval, Integrity};

/// Decides whether a request for secrets goes through and logs the decision.
pub struct SecretGate<'a> {
    settings: &'a dyn SettingsRepository,
    approver: &'a dyn Approver,
    log: &'a dyn SecretUseLog,
    clock: &'a dyn Clock,
    integrity: Option<&'a dyn IntegrityGuard>,
    grants: Option<&'a dyn ApprovalGrants>,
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
            integrity: None,
            grants: None,
        }
    }

    /// Adds the seal check and the approvals remembered for `approval-window`; every gate of
    /// the program has both, tests may leave them out.
    #[must_use]
    pub fn guarded(
        mut self,
        integrity: &'a dyn IntegrityGuard,
        grants: &'a dyn ApprovalGrants,
    ) -> Self {
        self.integrity = Some(integrity);
        self.grants = Some(grants);
        self
    }

    /// Lets the request through, asking first when approvals are on or the action always asks;
    /// logs it either way. A log that cannot be written stops the request, so nothing is handed
    /// out unrecorded.
    pub(crate) fn admit(&self, request: SecretRequest) -> Result<(), AppError> {
        let tampered = self.tampered()?;
        let settings = if tampered {
            safest()
        } else {
            self.settings.load()?
        };
        if request.action == SecretAction::Exec && !settings.exec {
            let refusal = if tampered {
                Refusal::Tampered
            } else {
                Refusal::ExecOff
            };
            return Err(AppError::NotApproved(refusal));
        }
        let now = self.clock.now();
        let outcome = self.decide(&request, &settings, now)?;
        if outcome == SecretOutcome::Approved {
            self.remember(&request, &settings, now)?;
        }
        self.log.record(&SecretUse {
            at: now,
            request,
            outcome,
        })?;
        match outcome {
            SecretOutcome::Given | SecretOutcome::Approved | SecretOutcome::Remembered => Ok(()),
            SecretOutcome::Denied => Err(AppError::NotApproved(Refusal::Denied)),
            SecretOutcome::NoPrompt => Err(AppError::NotApproved(Refusal::NoPrompt)),
        }
    }

    // Whether the security state differs from its seal, so the stored settings are not trusted.
    fn tampered(&self) -> Result<bool, AppError> {
        match self.integrity {
            Some(integrity) => Ok(integrity.integrity()? == Integrity::Tampered),
            None => Ok(false),
        }
    }

    // Asks the owner, unless the request needs no approval or one given within the window
    // still covers it.
    fn decide(
        &self,
        request: &SecretRequest,
        settings: &Settings,
        now: Timestamp,
    ) -> Result<SecretOutcome, AppError> {
        let asks = request.action.always_asks() || settings.reveal_confirm == RevealConfirm::On;
        if !asks {
            return Ok(SecretOutcome::Given);
        }
        if let (Some(grants), Some(credential)) =
            (self.windowed(request, settings), &request.credential)
            && grants.covered(credential, request.action, now)?
        {
            return Ok(SecretOutcome::Remembered);
        }
        Ok(match self.approver.ask(request) {
            Approval::Granted => SecretOutcome::Approved,
            Approval::Denied => SecretOutcome::Denied,
            Approval::Unavailable => SecretOutcome::NoPrompt,
        })
    }

    // Keeps an approval for `approval-window` minutes when the setting allows it.
    fn remember(
        &self,
        request: &SecretRequest,
        settings: &Settings,
        now: Timestamp,
    ) -> Result<(), AppError> {
        if let (Some(grants), Some(credential)) =
            (self.windowed(request, settings), &request.credential)
        {
            let seconds = i64::from(settings.approval_window.minutes()) * 60;
            let until = Timestamp::from_unix_seconds(now.unix_seconds().saturating_add(seconds));
            grants.grant(credential, request.action, until)?;
        }
        Ok(())
    }

    // The remembered approvals, when the action uses a secret and the window is open.
    fn windowed(
        &self,
        request: &SecretRequest,
        settings: &Settings,
    ) -> Option<&'a dyn ApprovalGrants> {
        let open = request.action.uses_secret() && settings.approval_window.minutes() > 0;
        self.grants.filter(|_| open)
    }
}

/// The settings used while the seal is broken: approvals every time, none remembered, and no
/// `cred exec`.
fn safest() -> Settings {
    Settings {
        reveal_confirm: RevealConfirm::On,
        exec: false,
        approval_window: rustymem_domain::ApprovalWindow::default(),
        ..Settings::default()
    }
}

#[cfg(test)]
pub(crate) mod fakes {
    use std::cell::{Cell, RefCell};

    use rustymem_domain::{
        CredentialName, ResultLimit, SecretAction, SecretRequest, SecretUse, SettingKey, Settings,
        Timestamp,
    };

    use super::SecretGate;
    use crate::error::AppError;
    use crate::ports::{
        ApprovalGrants, Approver, Clock, IntegrityGuard, SecretUseLog, SettingsRepository,
    };
    use crate::views::{Approval, Integrity, LogChain};

    /// Settings, an approver with a fixed answer, a log, a seal and remembered approvals, all in
    /// memory.
    pub(crate) struct GateWorld {
        pub settings: RefCell<Settings>,
        pub answer: Approval,
        pub asked: Cell<u32>,
        pub log: RefCell<Vec<SecretUse>>,
        pub seal: Cell<Integrity>,
        pub grants: RefCell<Vec<(CredentialName, SecretAction, Timestamp)>>,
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
                seal: Cell::new(Integrity::Intact),
                grants: RefCell::new(Vec::new()),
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
            SecretGate::new(self, self, self, self).guarded(self, self)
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

    impl IntegrityGuard for GateWorld {
        fn integrity(&self) -> Result<Integrity, AppError> {
            Ok(self.seal.get())
        }
        fn reseal(&self) -> Result<(), AppError> {
            self.seal.set(Integrity::Intact);
            Ok(())
        }
        fn log_chain(&self) -> Result<LogChain, AppError> {
            Ok(LogChain::Unsealed)
        }
        fn release(&self) -> Result<(), AppError> {
            self.seal.set(Integrity::Unsealed);
            Ok(())
        }
    }

    impl ApprovalGrants for GateWorld {
        fn grant(
            &self,
            credential: &CredentialName,
            action: SecretAction,
            until: Timestamp,
        ) -> Result<(), AppError> {
            self.grants
                .borrow_mut()
                .push((credential.clone(), action, until));
            Ok(())
        }
        fn covered(
            &self,
            credential: &CredentialName,
            action: SecretAction,
            now: Timestamp,
        ) -> Result<bool, AppError> {
            Ok(self.grants.borrow().iter().any(|(name, granted, until)| {
                name == credential && *granted == action && *until > now
            }))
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
    use rustymem_domain::{CredentialName, SecretAction, SecretRequest, SettingKey, Settings};

    use super::fakes::GateWorld;
    use crate::error::{AppError, Refusal};
    use crate::views::{Approval, Integrity};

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

    #[test]
    fn with_no_window_every_use_asks() {
        let world = GateWorld::confirming(Approval::Granted);
        world.gate().admit(exec_request()).unwrap();
        world.gate().admit(exec_request()).unwrap();
        assert_eq!(world.asked.get(), 2);
        assert_eq!(world.outcomes(), ["approved", "approved"]);
    }

    #[test]
    fn a_window_covers_the_same_credential_and_action_but_never_a_print() {
        let world = GateWorld::confirming(Approval::Granted);
        *world.settings.borrow_mut() = Settings::default()
            .with(SettingKey::ApprovalWindow, "30")
            .unwrap();
        world.gate().admit(exec_request()).unwrap();
        world.gate().admit(exec_request()).unwrap();
        assert_eq!(world.asked.get(), 1);
        assert_eq!(world.grants.borrow()[0].2.unix_seconds(), 42 + 30 * 60);
        world
            .gate()
            .admit(SecretRequest {
                action: SecretAction::Ssh,
                ..request()
            })
            .unwrap();
        world.gate().admit(request()).unwrap();
        assert_eq!(world.asked.get(), 3);
        assert_eq!(
            world.outcomes(),
            ["approved", "remembered", "approved", "approved"]
        );
    }

    #[test]
    fn with_exec_off_programs_get_nothing_and_nobody_is_asked() {
        let world = GateWorld::new(Approval::Granted);
        *world.settings.borrow_mut() = Settings::default().with(SettingKey::Exec, "off").unwrap();
        let refused = world.gate().admit(exec_request());
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::ExecOff))
        ));
        assert_eq!(world.asked.get(), 0);
    }

    #[test]
    fn a_broken_seal_ignores_the_stored_settings_and_asks_every_time() {
        let world = GateWorld::new(Approval::Granted);
        *world.settings.borrow_mut() = Settings::default()
            .with(SettingKey::RevealConfirm, "off")
            .unwrap()
            .with(SettingKey::ApprovalWindow, "60")
            .unwrap();
        world.seal.set(Integrity::Tampered);
        let refused = world.gate().admit(exec_request());
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Tampered))
        ));
        let ssh = || SecretRequest {
            action: SecretAction::Ssh,
            ..request()
        };
        world.gate().admit(ssh()).unwrap();
        world.gate().admit(ssh()).unwrap();
        assert_eq!(world.asked.get(), 2);
        assert_eq!(world.outcomes(), ["approved", "approved"]);
    }
}
