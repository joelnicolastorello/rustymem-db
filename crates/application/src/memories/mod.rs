//! Memory use cases.

mod add;
mod append;
mod edit;
mod index;
mod queries;
mod status;

pub use add::{AddMemory, AddMemoryInput};
pub use append::AppendMemory;
pub use edit::{EditMemory, EditMemoryInput};
pub use index::{IndexQueries, memory_index};
pub use queries::{LONG_MEMORY_BYTES, ListInput, LongMemory, MAX_SHOWN_NAMES, MemoryQueries};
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
        reads: RefCell<Vec<(String, i64)>>,
        filter: RefCell<Option<MemoryFilter>>,
        vanish: RefCell<bool>,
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
        fn summaries(&self, filter: &MemoryFilter) -> Result<Vec<MemorySummary>, AppError> {
            *self.filter.borrow_mut() = Some(filter.clone());
            Ok(Vec::new())
        }
        fn record_reads(&self, names: &[MemoryName], at: Timestamp) -> Result<usize, AppError> {
            let present = self
                .memory
                .borrow()
                .as_ref()
                .map(|memory| memory.name.clone());
            let counted: Vec<&MemoryName> = names
                .iter()
                .filter(|name| present.as_ref() == Some(*name) && !*self.vanish.borrow())
                .collect();
            let mut reads = self.reads.borrow_mut();
            reads.extend(
                counted
                    .iter()
                    .map(|name| (name.as_str().to_owned(), at.unix_seconds())),
            );
            Ok(counted.len())
        }
        fn all(&self) -> Result<Vec<Memory>, AppError> {
            Ok(self.memory.borrow().clone().into_iter().collect())
        }
        fn longer_than(&self, bytes: usize) -> Result<Vec<(MemoryName, usize)>, AppError> {
            Ok(self
                .memory
                .borrow()
                .iter()
                .filter(|memory| memory.status == Status::Active)
                .map(|memory| (memory.name.clone(), memory.body.as_str().len()))
                .filter(|(_, length)| *length > bytes)
                .collect())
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
            vanish: RefCell::new(false),
            memory: RefCell::new(Some(memory)),
            inside: Cell::new(false),
            read_outside: Cell::new(false),
            reads: RefCell::new(Vec::new()),
            filter: RefCell::new(None),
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

    #[test]
    fn show_counts_a_read_for_each_memory_it_returns() {
        let store = store();
        let queries = MemoryQueries::new(&store, &store);
        // A name asked twice is loaded and shown once.
        let twice = ["note".to_owned(), "note".to_owned()];
        assert_eq!(queries.show(&twice, &store).unwrap().len(), 1);
        assert_eq!(*store.reads.borrow(), [("note".to_owned(), 7)]);
        *store.vanish.borrow_mut() = true;
        assert!(matches!(
            queries.show(&["note".to_owned()], &store),
            Err(AppError::Conflict)
        ));
        *store.vanish.borrow_mut() = false;
        store.memory.borrow_mut().take();
        assert!(queries.show(&["note".to_owned()], &store).is_err());
        assert_eq!(store.reads.borrow().len(), 1);
    }

    #[test]
    fn show_takes_a_bounded_number_of_names_and_shows_a_repeated_one_once() {
        let store = store();
        let queries = MemoryQueries::new(&store, &store);
        let many: Vec<String> = (0..=MAX_SHOWN_NAMES).map(|n| format!("m{n}")).collect();
        assert!(matches!(
            queries.show(&many, &store),
            Err(AppError::Invalid(_))
        ));
        assert!(store.reads.borrow().is_empty());
        // A repeated name counts toward the limit but is shown once.
        let repeated = vec!["note".to_owned(); MAX_SHOWN_NAMES];
        assert_eq!(queries.show(&repeated, &store).unwrap().len(), 1);
        assert_eq!(store.reads.borrow().len(), 1);
    }

    #[test]
    fn long_lists_only_active_memories_past_the_limit() {
        let store = store();
        let queries = MemoryQueries::new(&store, &store);
        assert_eq!(queries.long().unwrap(), Vec::new());
        let mut memory = store.memory.borrow().clone().unwrap();
        memory.body = Body::new(&"x".repeat(LONG_MEMORY_BYTES + 1)).unwrap();
        *store.memory.borrow_mut() = Some(memory.clone());
        let long = queries.long().unwrap();
        assert_eq!(long.len(), 1);
        assert_eq!(long[0].bytes, LONG_MEMORY_BYTES + 1);
        memory.status = Status::Archived;
        *store.memory.borrow_mut() = Some(memory);
        assert_eq!(queries.long().unwrap(), Vec::new());
        assert!(store.reads.borrow().is_empty());
    }

    #[test]
    fn list_unused_looks_before_the_cutoff_and_checks_the_days() {
        let store = store();
        let queries = MemoryQueries::new(&store, &store);
        let mut input = ListInput {
            unused: true,
            ..ListInput::default()
        };
        queries.list(&input).unwrap();
        let expected = Timestamp::from_unix_seconds(7 - 60 * 86_400);
        assert_eq!(
            *store.filter.borrow(),
            Some(MemoryFilter::Unused { before: expected })
        );
        input.days = Some(3651);
        assert!(queries.list(&input).is_err());
        input.days = Some(0);
        assert!(queries.list(&input).is_err());
    }
}
