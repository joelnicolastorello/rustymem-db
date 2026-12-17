//! Memory reads: full memories and listings.

use rustymem_domain::{Memory, MemoryName, TopicName, UnusedDays};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository};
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

    /// Full memories by name, in the order asked; each one counts as read.
    pub fn show(&self, names: &[String]) -> Result<Vec<Memory>, AppError> {
        let found: Vec<Memory> = names
            .iter()
            .map(|name| find_existing(self.memories, &MemoryName::new(name)?))
            .collect::<Result<_, _>>()?;
        let read: Vec<MemoryName> = found.iter().map(|memory| memory.name.clone()).collect();
        self.memories.record_reads(&read, self.clock.now())?;
        Ok(found)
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
}
