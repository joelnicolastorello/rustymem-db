//! Use case: append a paragraph to a memory.

use rustymem_domain::{Body, Memory, MemoryName};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository};

/// Adds text at the end of a memory without resending its body.
pub struct AppendMemory<'a> {
    memories: &'a dyn MemoryRepository,
    clock: &'a dyn Clock,
}

impl<'a> AppendMemory<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(memories: &'a dyn MemoryRepository, clock: &'a dyn Clock) -> Self {
        Self { memories, clock }
    }

    /// Appends the text as a new paragraph.
    pub fn execute(&self, name: &str, text: &str) -> Result<Memory, AppError> {
        let mut memory = find_existing(self.memories, &MemoryName::new(name)?)?;
        memory.body = memory.body.appended(&Body::new(text)?)?;
        memory.updated = self.clock.now();
        self.memories.update(&memory)?;
        Ok(memory)
    }
}
