//! Use case: change fields of a memory.

use rustymem_domain::{Body, Description, Memory, MemoryKind, MemoryName, Pin, TopicName};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository, TopicRepository, UnitOfWork};
use crate::transaction::in_transaction;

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

/// The validated changes of an edit.
struct Changes {
    topic: Option<TopicName>,
    kind: Option<MemoryKind>,
    description: Option<Description>,
    body: Option<Body>,
    pin: Option<Pin>,
}

impl Changes {
    // Validates every given field before the transaction starts.
    fn parse(input: &EditMemoryInput) -> Result<Self, AppError> {
        Ok(Self {
            topic: input.topic.as_deref().map(TopicName::new).transpose()?,
            kind: input.kind.as_deref().map(MemoryKind::parse).transpose()?,
            description: input
                .description
                .as_deref()
                .map(Description::new)
                .transpose()?,
            body: input.body.as_deref().map(Body::new).transpose()?,
            pin: input.pinned.map(Pin::from_flag),
        })
    }

    // Copies the changed fields onto the stored memory.
    fn apply(&self, memory: &mut Memory) {
        if let Some(topic) = &self.topic {
            memory.topic = topic.clone();
        }
        if let Some(kind) = self.kind {
            memory.kind = kind;
        }
        if let Some(description) = &self.description {
            memory.description = description.clone();
        }
        if let Some(body) = &self.body {
            memory.body = body.clone();
        }
        if let Some(pin) = self.pin {
            memory.pin = pin;
        }
    }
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

    /// Validates each given field, then reads and saves the memory in one transaction.
    pub fn execute(&self, input: &EditMemoryInput) -> Result<Memory, AppError> {
        let name = MemoryName::new(&input.name)?;
        let changes = Changes::parse(input)?;
        let now = self.clock.now();
        in_transaction(self.work, || {
            let mut memory = find_existing(self.memories, &name)?;
            changes.apply(&mut memory);
            memory.updated = now;
            self.topics.ensure(&memory.topic, now)?;
            self.memories.update(&memory)?;
            Ok(memory)
        })
    }
}
