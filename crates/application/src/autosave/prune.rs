//! Use case: forget hook bookkeeping of old sessions.

use crate::error::AppError;
use crate::ports::{Clock, SessionRepository};

const KEEP_DAYS: i64 = 30;

/// Deletes session states untouched for 30 days.
pub struct PruneSessions<'a> {
    sessions: &'a dyn SessionRepository,
    clock: &'a dyn Clock,
}

impl<'a> PruneSessions<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(sessions: &'a dyn SessionRepository, clock: &'a dyn Clock) -> Self {
        Self { sessions, clock }
    }

    /// Prunes and returns how many sessions were deleted.
    pub fn execute(&self) -> Result<u64, AppError> {
        self.sessions.prune(self.clock.now().days_before(KEEP_DAYS))
    }
}
