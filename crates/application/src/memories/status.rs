//! Use case: archive, restore or purge a memory.

use rustymem_domain::{MemoryName, Status};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository, UnitOfWork};
use crate::transaction::in_transaction;

/// What happens to the memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusChange {
    Archive,
    Restore,
    Purge,
}

/// Moves a memory between active and archived, or deletes it for good.
pub struct ChangeMemoryStatus<'a> {
    memories: &'a dyn MemoryRepository,
    work: &'a dyn UnitOfWork,
    clock: &'a dyn Clock,
}

impl<'a> ChangeMemoryStatus<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        memories: &'a dyn MemoryRepository,
        work: &'a dyn UnitOfWork,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            memories,
            work,
            clock,
        }
    }

    /// Applies the change to an existing memory, reading and writing in one transaction.
    pub fn execute(&self, name: &str, change: StatusChange) -> Result<(), AppError> {
        let name = MemoryName::new(name)?;
        let now = self.clock.now();
        in_transaction(self.work, || {
            let mut memory = find_existing(self.memories, &name)?;
            memory.status = match change {
                StatusChange::Purge => return self.memories.purge(&name),
                StatusChange::Archive => Status::Archived,
                StatusChange::Restore => Status::Active,
            };
            memory.updated = now;
            self.memories.update(&memory)
        })
    }
}
