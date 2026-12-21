//! Memory reads: full memories and listings.

use std::collections::HashSet;

use rustymem_domain::{DomainError, Field, Memory, MemoryName, Reason, TopicName, UnusedDays};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository, UnitOfWork};
use crate::transaction::in_transaction;
use crate::views::{MemoryFilter, MemorySummary};

/// Which memories to list, as received from the edge.
#[derive(Debug, Clone, Default)]
pub struct ListInput {
    pub topic: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    /// Only memories nobody read for `days` days.
    pub unused: bool,
    pub days: Option<u32>,
}

/// Bytes past which a memory is long: it is read whole, so `doctor` suggests splitting it.
pub const LONG_MEMORY_BYTES: usize = 6000;

/// Most names one `show` request takes, on the command line, through the agent and over MCP.
pub const MAX_SHOWN_NAMES: usize = 20;

/// A memory whose body is longer than [`LONG_MEMORY_BYTES`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LongMemory {
    pub name: MemoryName,
    pub bytes: usize,
}

/// Reads memories.
pub struct MemoryQueries<'a> {
    memories: &'a dyn MemoryRepository,
    clock: &'a dyn Clock,
}

impl<'a> MemoryQueries<'a> {
    /// Wires the queries.
    #[must_use]
    pub fn new(memories: &'a dyn MemoryRepository, clock: &'a dyn Clock) -> Self {
        Self { memories, clock }
    }

    /// Full memories by name, at most [`MAX_SHOWN_NAMES`] names, in the order first asked; a name
    /// asked twice is read and shown once. The reads and the counts happen in one transaction, and a memory that vanished in
    /// between is a conflict that counts nothing.
    pub fn show(&self, names: &[String], work: &dyn UnitOfWork) -> Result<Vec<Memory>, AppError> {
        if names.len() > MAX_SHOWN_NAMES {
            return Err(DomainError::new(
                Field::MemoryName,
                Reason::TooMany {
                    max: MAX_SHOWN_NAMES,
                },
            )
            .into());
        }
        let mut seen: HashSet<MemoryName> = HashSet::with_capacity(names.len());
        let mut wanted: Vec<MemoryName> = Vec::with_capacity(names.len());
        for name in names {
            let name = MemoryName::new(name)?;
            if seen.insert(name.clone()) {
                wanted.push(name);
            }
        }
        in_transaction(work, || {
            let found: Vec<Memory> = wanted
                .iter()
                .map(|name| find_existing(self.memories, name))
                .collect::<Result<_, _>>()?;
            if self.memories.record_reads(&wanted, self.clock.now())? != wanted.len() {
                return Err(AppError::Conflict);
            }
            Ok(found)
        })
    }

    /// Summaries for a listing.
    pub fn list(&self, input: &ListInput) -> Result<Vec<MemorySummary>, AppError> {
        let filter = if input.unused {
            let days = UnusedDays::new(input.days)?;
            let before = self.clock.now().days_before(i64::from(days.get()));
            MemoryFilter::Unused { before }
        } else {
            match (&input.topic, input.pinned, input.archived) {
                (_, _, true) => MemoryFilter::Archived,
                (_, true, _) => MemoryFilter::Pinned,
                (Some(topic), _, _) => MemoryFilter::Topic(TopicName::new(topic)?),
                (None, false, false) => MemoryFilter::Active,
            }
        };
        self.memories.summaries(&filter)
    }

    /// Active memories longer than [`LONG_MEMORY_BYTES`], longest first; reading them counts as
    /// no read.
    pub fn long(&self) -> Result<Vec<LongMemory>, AppError> {
        let mut long: Vec<LongMemory> = self
            .memories
            .longer_than(LONG_MEMORY_BYTES)?
            .into_iter()
            .map(|(name, bytes)| LongMemory { name, bytes })
            .collect();
        long.sort_by(|a, b| b.bytes.cmp(&a.bytes).then_with(|| a.name.cmp(&b.name)));
        Ok(long)
    }
}
