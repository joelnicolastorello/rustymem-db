//! Use case: archive, restore or purge a memory.

use rustymem_domain::{MemoryName, Status};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository};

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
    clock: &'a dyn Clock,
}

impl<'a> ChangeMemoryStatus<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(memories: &'a dyn MemoryRepository, clock: &'a dyn Clock) -> Self {
        Self { memories, clock }
    }

    /// Applies the change to an existing memory.
    pub fn execute(&self, name: &str, change: StatusChange) -> Result<(), AppError> {
        let name = MemoryName::new(name)?;
        let mut memory = find_existing(self.memories, &name)?;
        let status = match change {
            StatusChange::Purge => return self.memories.purge(&name),
            StatusChange::Archive => Status::Archived,
            StatusChange::Restore => Status::Active,
        };
        memory.status = status;
        memory.updated = self.clock.now();
        self.memories.update(&memory)
    }
}
