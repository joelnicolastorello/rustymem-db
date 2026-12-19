//! Use cases: seal the security state as the owner's, and check the log chain.

use rustymem_domain::{SecretAction, SecretRequest};

use super::SecretGate;
use crate::error::AppError;
use crate::ports::IntegrityGuard;
use crate::views::LogChain;

/// Seals the current settings, credentials and log after the owner approves (`cred seal`).
pub struct SealState<'a> {
    integrity: &'a dyn IntegrityGuard,
    gate: &'a SecretGate<'a>,
}

impl<'a> SealState<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(integrity: &'a dyn IntegrityGuard, gate: &'a SecretGate<'a>) -> Self {
        Self { integrity, gate }
    }

    /// Asks the owner, then seals.
    pub fn execute(&self) -> Result<(), AppError> {
        self.gate.admit(SecretRequest {
            action: SecretAction::Reseal,
            credential: None,
            command: None,
        })?;
        self.integrity.reseal()
    }

    /// Whether the log entries still follow each other (`cred log --verify`).
    pub fn verify_log(&self) -> Result<LogChain, AppError> {
        self.integrity.log_chain()
    }
}
