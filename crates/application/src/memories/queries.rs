//! Memory reads: full memories and listings.

use rustymem_domain::{Memory, MemoryName, TopicName, UnusedDays};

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

    /// Full memories by name, in the order asked; each distinct one counts as one read. The
    /// reads and the counts happen in one transaction, and a memory that vanished in between
    /// is a conflict that counts nothing.
    pub fn show(&self, names: &[String], work: &dyn UnitOfWork) -> Result<Vec<Memory>, AppError> {
        let wanted: Vec<MemoryName> = names
            .iter()
            .map(|name| MemoryName::new(name))
            .collect::<Result<_, _>>()?;
        in_transaction(work, || {
            let found: Vec<Memory> = wanted
                .iter()
                .map(|name| find_existing(self.memories, name))
                .collect::<Result<_, _>>()?;
            let mut read: Vec<MemoryName> = Vec::new();
            for memory in &found {
                if !read.contains(&memory.name) {
                    read.push(memory.name.clone());
                }
            }
            if self.memories.record_reads(&read, self.clock.now())? != read.len() {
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
