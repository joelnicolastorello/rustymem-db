//! Use case: add a memory.

use rustymem_domain::{Body, Description, Memory, MemoryKind, MemoryName, Pin, Status, TopicName};

use crate::error::{AppError, Entity};
use crate::ports::{Clock, MemoryRepository, TopicRepository, UnitOfWork};

/// A new memory as received from the edge.
#[derive(Debug, Clone, Default)]
pub struct AddMemoryInput {
    pub name: String,
    pub topic: String,
    pub kind: String,
    pub description: String,
    pub body: String,
    pub pinned: bool,
    pub replace: bool,
}

/// Adds a memory and creates its topic when missing.
pub struct AddMemory<'a> {
    memories: &'a dyn MemoryRepository,
    topics: &'a dyn TopicRepository,
    work: &'a dyn UnitOfWork,
    clock: &'a dyn Clock,
}

impl<'a> AddMemory<'a> {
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

    /// Validates the input and stores the memory in one transaction.
    pub fn execute(&self, input: &AddMemoryInput) -> Result<Memory, AppError> {
        let now = self.clock.now();
        let mut memory = Memory {
            name: MemoryName::new(&input.name)?,
            topic: TopicName::new(&input.topic)?,
            kind: MemoryKind::parse(&input.kind)?,
            description: Description::new(&input.description)?,
            body: Body::new(&input.body)?,
            pin: Pin::from_flag(input.pinned),
            status: Status::Active,
            created: now,
            updated: now,
        };
        self.work.run(&mut || {
            self.topics.ensure(&memory.topic, now)?;
            match self.memories.find(&memory.name)? {
                None => self.memories.insert(&memory),
                Some(existing) if input.replace => {
                    memory.created = existing.created;
                    self.memories.update(&memory)
                }
                Some(_) => Err(AppError::AlreadyExists {
                    entity: Entity::Memory,
                    name: input.name.clone(),
                }),
            }
        })?;
        Ok(memory)
    }
}
