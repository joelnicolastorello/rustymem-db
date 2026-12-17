//! Memory use cases.

mod add;
mod append;
mod edit;
mod queries;
mod status;

pub use add::{AddMemory, AddMemoryInput};
pub use append::AppendMemory;
pub use edit::{EditMemory, EditMemoryInput};
pub use queries::{ListInput, MemoryQueries};
pub use status::{ChangeMemoryStatus, StatusChange};

use rustymem_domain::{Memory, MemoryName};

use crate::error::{AppError, Entity};
use crate::ports::MemoryRepository;

/// Loads a memory or fails with `NotFound`.
pub(crate) fn find_existing(
    memories: &dyn MemoryRepository,
    name: &MemoryName,
) -> Result<Memory, AppError> {
    memories.find(name)?.ok_or_else(|| AppError::NotFound {
        entity: Entity::Memory,
        name: name.as_str().to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};

    use rustymem_domain::{Body, Description, MemoryKind, Pin, Status, Timestamp, TopicName};

    use super::*;
    use crate::ports::{Clock, TopicRepository, UnitOfWork};
    use crate::views::{MemoryFilter, MemorySummary, TopicSummary};

    /// One stored memory and whether some read happened outside a transaction.
    struct Store {
        memory: RefCell<Option<Memory>>,
        inside: Cell<bool>,
        read_outside: Cell<bool>,
    }

    impl MemoryRepository for Store {
        fn find(&self, _: &MemoryName) -> Result<Option<Memory>, AppError> {
            if !self.inside.get() {
                self.read_outside.set(true);
            }
            Ok(self.memory.borrow().clone())
        }
        fn insert(&self, memory: &Memory) -> Result<(), AppError> {
            *self.memory.borrow_mut() = Some(memory.clone());
            Ok(())
        }
        fn update(&self, memory: &Memory) -> Result<(), AppError> {
            *self.memory.borrow_mut() = Some(memory.clone());
            Ok(())
        }
        fn purge(&self, _: &MemoryName) -> Result<(), AppError> {
            *self.memory.borrow_mut() = None;
            Ok(())
        }
        fn summaries(&self, _: &MemoryFilter) -> Result<Vec<MemorySummary>, AppError> {
            Ok(Vec::new())
        }
        fn all(&self) -> Result<Vec<Memory>, AppError> {
            Ok(Vec::new())
        }
    }

    impl TopicRepository for Store {
        fn ensure(&self, _: &TopicName, _: Timestamp) -> Result<(), AppError> {
            Ok(())
        }
        fn describe(&self, _: &TopicName, _: &Description, _: Timestamp) -> Result<(), AppError> {
            Ok(())
        }
        fn list(&self) -> Result<Vec<TopicSummary>, AppError> {
            Ok(Vec::new())
        }
    }

    impl UnitOfWork for Store {
        fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
            self.inside.set(true);
            let result = operation();
            self.inside.set(false);
            result
        }
    }

    impl Clock for Store {
        fn now(&self) -> Timestamp {
            Timestamp::from_unix_seconds(7)
        }
    }

    fn store() -> Store {
        let memory = Memory {
            name: MemoryName::new("note").unwrap(),
            topic: TopicName::new("general").unwrap(),
            kind: MemoryKind::Reference,
            description: Description::new("A note").unwrap(),
            body: Body::new("First.").unwrap(),
            pin: Pin::Normal,
            status: Status::Active,
            created: Timestamp::from_unix_seconds(1),
            updated: Timestamp::from_unix_seconds(1),
        };
        Store {
            memory: RefCell::new(Some(memory)),
            inside: Cell::new(false),
            read_outside: Cell::new(false),
        }
    }

    #[test]
    fn changes_read_the_memory_inside_their_transaction() {
        let store = store();
        AppendMemory::new(&store, &store, &store)
            .execute("note", "Second.")
            .unwrap();
        let input = EditMemoryInput {
            name: "note".to_owned(),
            description: Some("Edited".to_owned()),
            ..EditMemoryInput::default()
        };
        EditMemory::new(&store, &store, &store, &store)
            .execute(&input)
            .unwrap();
        ChangeMemoryStatus::new(&store, &store, &store)
            .execute("note", StatusChange::Archive)
            .unwrap();
        assert!(!store.read_outside.get());
        let saved = store.memory.borrow().clone().unwrap();
        assert_eq!(saved.body.as_str(), "First.\n\nSecond.");
        assert_eq!(saved.description.as_str(), "Edited");
        assert_eq!(saved.status, Status::Archived);
        assert_eq!(saved.updated, Timestamp::from_unix_seconds(7));
    }
}
