//! The gate every secret passes through: approval when it is on, and an entry in the log always.

use rustymem_domain::{
    CredentialName, RevealConfirm, SecretAction, SecretOutcome, SecretRequest, SecretUse, Settings,
    Timestamp,
};

use crate::error::{AppError, Refusal};
use crate::ports::{
    ApprovalGrants, Approver, Clock, IntegrityGuard, SecretUseLog, SettingsRepository, UnitOfWork,
};
use crate::transaction::in_transaction;
use crate::views::{Approval, Integrity};

/// Checks, after the owner answered, that what the request was decided on is unchanged.
pub(crate) type StillCurrent<'c> = &'c dyn Fn() -> Result<(), AppError>;

/// How a request went through, so the policy it was decided under can be checked again under
/// the write lock, right before the secret is read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Admission {
    action: SecretAction,
    outcome: SecretOutcome,
}

/// Decides whether a request for secrets goes through and logs the decision.
pub struct SecretGate<'a> {
    settings: &'a dyn SettingsRepository,
    approver: &'a dyn Approver,
    log: &'a dyn SecretUseLog,
    clock: &'a dyn Clock,
    integrity: Option<&'a dyn IntegrityGuard>,
    grants: Option<&'a dyn ApprovalGrants>,
    work: Option<&'a dyn UnitOfWork>,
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
            work: None,
        }
    }

    /// Adds the seal check and the approvals remembered for `approval-window`, kept in the
    /// transactions of `work`; every gate of the program has them, tests may leave them out.
    #[must_use]
    pub fn guarded(
        mut self,
        integrity: &'a dyn IntegrityGuard,
        grants: &'a dyn ApprovalGrants,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        self.integrity = Some(integrity);
        self.grants = Some(grants);
        self.work = Some(work);
        self
    }

    /// Lets the request through, asking first when approvals are on or the action always asks;
    /// logs it either way. A log that cannot be written stops the request, so nothing is handed
    /// out unrecorded, and an approval is remembered only after its entry is in the log.
    pub(crate) fn admit(&self, request: SecretRequest) -> Result<Admission, AppError> {
        self.admit_while(request, &|| Ok(()))
    }

    /// Runs `step` holding the write lock of the gate's transactions, when it has them: a
    /// credential write (which changes the keychain inside its own transaction) can then not
    /// land between what `step` checks and what it reads.
    pub(crate) fn locked<T>(
        &self,
        mut step: impl FnMut() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        if let Some(work) = self.work {
            in_transaction(work, step)
        } else {
            step()
        }
    }

    /// Like [`Self::admit`]; when the owner approves, `current` must still hold before the
    /// approval is remembered, checked in the same transaction that remembers it (with the
    /// window of the settings as they are then), so an approval given while the credential or
    /// the window changed is logged but never kept for later.
    pub(crate) fn admit_while(
        &self,
        request: SecretRequest,
        current: StillCurrent<'_>,
    ) -> Result<Admission, AppError> {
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
        let action = request.action;
        let outcome = self.decide(&request, &settings, now)?;
        let entry = SecretUse {
            at: now,
            request: request.for_log(),
            outcome,
        };
        self.log.record(&entry)?;
        if outcome == SecretOutcome::Approved {
            self.remember(&entry, &settings, tampered, current)?;
        }
        match outcome {
            SecretOutcome::Given | SecretOutcome::Approved | SecretOutcome::Remembered => {
                Ok(Admission { action, outcome })
            }
            SecretOutcome::Denied => Err(AppError::NotApproved(Refusal::Denied)),
            SecretOutcome::NoPrompt => Err(AppError::NotApproved(Refusal::NoPrompt)),
        }
    }

    /// Checks, under the write lock and right before the secret is read, that the settings as
    /// they are now still let this admission through: `cred exec` still on, and a request that
    /// went through without a question (approvals off, or a remembered approval) still needs
    /// none. A fresh approval of this exact request stands. A change means `Conflict`: the
    /// command is run again and asks under the new settings.
    pub(crate) fn recheck(
        &self,
        admission: Admission,
        credential: &CredentialName,
    ) -> Result<(), AppError> {
        let tampered = self.tampered()?;
        let settings = if tampered {
            safest()
        } else {
            self.settings.load()?
        };
        if admission.action == SecretAction::Exec && !settings.exec {
            let refusal = if tampered {
                Refusal::Tampered
            } else {
                Refusal::ExecOff
            };
            return Err(AppError::NotApproved(refusal));
        }
        let asks = admission.action.always_asks() || settings.reveal_confirm == RevealConfirm::On;
        let still = match admission.outcome {
            SecretOutcome::Given => !asks,
            SecretOutcome::Remembered => {
                self.still_covered(admission.action, credential, &settings)?
            }
            SecretOutcome::Approved => true,
            SecretOutcome::Denied | SecretOutcome::NoPrompt => false,
        };
        if still {
            Ok(())
        } else {
            Err(AppError::Conflict)
        }
    }

    // Whether a remembered approval still covers the action under the current settings.
    fn still_covered(
        &self,
        action: SecretAction,
        credential: &CredentialName,
        settings: &Settings,
    ) -> Result<bool, AppError> {
        let open = action.uses_secret() && settings.approval_window.minutes() > 0;
        match self.grants {
            Some(grants) if open => grants.covered(credential, action, self.clock.now()),
            _ => Ok(false),
        }
    }

    // Whether the security state differs from its seal, or a seal exists that cannot be
    // checked now, so the stored settings are not trusted.
    fn tampered(&self) -> Result<bool, AppError> {
        match self.integrity {
            Some(integrity) => Ok(matches!(
                integrity.integrity()?,
                Integrity::Tampered | Integrity::Unverified
            )),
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
        let windowed = self.windowed(request, settings);
        if let (Some(grants), Some(credential)) = (windowed, &request.credential)
            && grants.covered(credential, request.action, now)?
        {
            return Ok(SecretOutcome::Remembered);
        }
        let reuse = match (windowed, &request.credential) {
            (Some(_), Some(_)) => settings.approval_window.minutes(),
            _ => 0,
        };
        Ok(match self.approver.ask(request, reuse) {
            Approval::Granted => SecretOutcome::Approved,
            Approval::Denied => SecretOutcome::Denied,
            Approval::Unavailable => SecretOutcome::NoPrompt,
        })
    }

    // Keeps an approval for `approval-window` minutes when the setting allows it, after
    // checking in one transaction that the request still stands and taking the shorter of the
    // window asked under and the window now.
    fn remember(
        &self,
        entry: &SecretUse,
        asked_under: &Settings,
        tampered: bool,
        current: StillCurrent<'_>,
    ) -> Result<(), AppError> {
        let (request, now) = (&entry.request, entry.at);
        let (Some(_), Some(credential), Some(work)) = (
            self.windowed(request, asked_under),
            &request.credential,
            self.work,
        ) else {
            return current();
        };
        in_transaction(work, || {
            current()?;
            let now_settings = if tampered {
                safest()
            } else {
                self.settings.load()?
            };
            let minutes = asked_under
                .approval_window
                .min(now_settings.approval_window)
                .minutes();
            if let (Some(grants), true) = (self.grants, minutes > 0) {
                let seconds = i64::from(minutes) * 60;
                let until =
                    Timestamp::from_unix_seconds(now.unix_seconds().saturating_add(seconds));
                grants.grant(credential, request.action, until)?;
            }
            Ok(())
        })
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
        UnitOfWork,
    };
    use crate::views::{Approval, Integrity, LogChain};

    /// Settings, an approver with a fixed answer, a log, a seal and remembered approvals, all in
    /// memory.
    pub(crate) struct GateWorld {
        pub settings: RefCell<Settings>,
        pub answer: Approval,
        pub asked: Cell<u32>,
        pub log: RefCell<Vec<SecretUse>>,
        pub log_fails: Cell<bool>,
        pub seal: Cell<Integrity>,
        pub grants: RefCell<Vec<(CredentialName, SecretAction, Timestamp)>>,
        /// Settings another command stores when the next transaction begins.
        pub meanwhile: RefCell<Option<Settings>>,
        /// Whether a transaction is running now.
        pub inside: Cell<bool>,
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
                log_fails: Cell::new(false),
                seal: Cell::new(Integrity::Intact),
                grants: RefCell::new(Vec::new()),
                meanwhile: RefCell::new(None),
                inside: Cell::new(false),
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
            SecretGate::new(self, self, self, self).guarded(self, self, self)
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

    impl UnitOfWork for GateWorld {
        fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
            if let Some(other) = self.meanwhile.borrow_mut().take() {
                *self.settings.borrow_mut() = other;
            }
            let outer = self.inside.replace(true);
            let result = operation();
            self.inside.set(outer);
            result
        }
    }

    impl Approver for GateWorld {
        fn ask(&self, _: &SecretRequest, _: u32) -> Approval {
            self.asked.set(self.asked.get() + 1);
            self.answer
        }
    }

    impl SecretUseLog for GateWorld {
        fn record(&self, entry: &SecretUse) -> Result<(), AppError> {
            if self.log_fails.get() {
                return Err(AppError::Storage {
                    detail: "log full".to_owned(),
                });
            }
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

    #[test]
    fn a_seal_whose_key_cannot_be_read_counts_as_broken() {
        let world = GateWorld::new(Approval::Granted);
        world.seal.set(Integrity::Unverified);
        let refused = world.gate().admit(exec_request());
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Tampered))
        ));
    }

    #[test]
    fn an_approval_whose_log_entry_fails_is_not_remembered() {
        let world = GateWorld::confirming(Approval::Granted);
        *world.settings.borrow_mut() = Settings::default()
            .with(SettingKey::ApprovalWindow, "30")
            .unwrap();
        world.log_fails.set(true);
        assert!(world.gate().admit(exec_request()).is_err());
        assert!(world.grants.borrow().is_empty());
    }

    #[test]
    fn an_approval_given_while_the_credential_changed_is_logged_but_not_kept() {
        let world = GateWorld::confirming(Approval::Granted);
        *world.settings.borrow_mut() = Settings::default()
            .with(SettingKey::ApprovalWindow, "30")
            .unwrap();
        let changed = world
            .gate()
            .admit_while(exec_request(), &|| Err(AppError::Conflict));
        assert!(matches!(changed, Err(AppError::Conflict)));
        assert_eq!(world.outcomes(), ["approved"]);
        assert!(world.grants.borrow().is_empty());
    }

    #[test]
    fn a_window_shortened_during_the_dialog_keeps_the_shorter_one() {
        let world = GateWorld::confirming(Approval::Granted);
        *world.settings.borrow_mut() = Settings::default()
            .with(SettingKey::ApprovalWindow, "30")
            .unwrap();
        let shorter = Settings::default()
            .with(SettingKey::ApprovalWindow, "5")
            .unwrap();
        *world.meanwhile.borrow_mut() = Some(shorter);
        world.gate().admit(exec_request()).unwrap();
        assert_eq!(world.grants.borrow()[0].2.unix_seconds(), 42 + 5 * 60);
    }
}
