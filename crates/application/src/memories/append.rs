//! Use case: append a paragraph to a memory.

use rustymem_domain::{Body, Memory, MemoryName};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository, UnitOfWork};
use crate::transaction::in_transaction;

/// Adds text at the end of a memory without resending its body.
pub struct AppendMemory<'a> {
    memories: &'a dyn MemoryRepository,
    work: &'a dyn UnitOfWork,
    clock: &'a dyn Clock,
}

impl<'a> AppendMemory<'a> {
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

    /// Appends the text as a new paragraph, reading and writing in one transaction.
    pub fn execute(&self, name: &str, text: &str) -> Result<Memory, AppError> {
        let name = MemoryName::new(name)?;
        let extra = Body::new(text)?;
        let now = self.clock.now();
        in_transaction(self.work, || {
            let mut memory = find_existing(self.memories, &name)?;
            memory.body = memory.body.appended(&extra)?;
            memory.updated = now;
            self.memories.update(&memory)?;
            Ok(memory)
        })
    }
}
