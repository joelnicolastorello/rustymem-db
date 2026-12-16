//! Use case: change fields of a memory.

use rustymem_domain::{Body, Description, Memory, MemoryKind, MemoryName, Pin, TopicName};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository, TopicRepository, UnitOfWork};

/// Changes to a memory; `None` keeps the stored value.
#[derive(Debug, Clone, Default)]
pub struct EditMemoryInput {
    pub name: String,
    pub topic: Option<String>,
    pub kind: Option<String>,
    pub description: Option<String>,
    pub body: Option<String>,
    pub pinned: Option<bool>,
}

/// Changes the fields that come in the input.
pub struct EditMemory<'a> {
    memories: &'a dyn MemoryRepository,
    topics: &'a dyn TopicRepository,
    work: &'a dyn UnitOfWork,
    clock: &'a dyn Clock,
}

impl<'a> EditMemory<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        memories: &'a dyn MemoryRepository,
        topics: &'a dyn TopicRepository,
        work: &'a dyn UnitOfWork,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            memories,
            topics,
            work,
            clock,
        }
    }

    /// Validates each given field and saves the memory.
    pub fn execute(&self, input: &EditMemoryInput) -> Result<Memory, AppError> {
        let mut memory = find_existing(self.memories, &MemoryName::new(&input.name)?)?;
        if let Some(topic) = &input.topic {
            memory.topic = TopicName::new(topic)?;
        }
        if let Some(kind) = &input.kind {
            memory.kind = MemoryKind::parse(kind)?;
        }
        if let Some(description) = &input.description {
            memory.description = Description::new(description)?;
        }
        if let Some(body) = &input.body {
            memory.body = Body::new(body)?;
        }
        if let Some(pinned) = input.pinned {
            memory.pin = Pin::from_flag(pinned);
        }
        memory.updated = self.clock.now();
        self.work.run(&mut || {
            self.topics.ensure(&memory.topic, memory.updated)?;
            self.memories.update(&memory)
        })?;
        Ok(memory)
    }
}
