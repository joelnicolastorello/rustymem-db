//! Memory reads: full memories, listings and the session index.

use rustymem_domain::{Memory, MemoryName, TopicName};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{MemoryRepository, SettingsRepository, TopicRepository};
use crate::views::{MemoryFilter, MemorySummary, SessionIndex};

/// Which memories to list, as received from the edge.
#[derive(Debug, Clone, Default)]
pub struct ListInput {
    pub topic: Option<String>,
    pub pinned: bool,
    pub archived: bool,
}

/// Reads memories.
pub struct MemoryQueries<'a> {
    memories: &'a dyn MemoryRepository,
    topics: &'a dyn TopicRepository,
    settings: &'a dyn SettingsRepository,
}

impl<'a> MemoryQueries<'a> {
    /// Wires the queries.
    #[must_use]
    pub fn new(
        memories: &'a dyn MemoryRepository,
        topics: &'a dyn TopicRepository,
        settings: &'a dyn SettingsRepository,
    ) -> Self {
        Self {
            memories,
            topics,
            settings,
        }
    }

    /// Full memories by name, in the order asked.
    pub fn show(&self, names: &[String]) -> Result<Vec<Memory>, AppError> {
        names
            .iter()
            .map(|name| find_existing(self.memories, &MemoryName::new(name)?))
            .collect()
    }

    /// Summaries for a listing.
    pub fn list(&self, input: &ListInput) -> Result<Vec<MemorySummary>, AppError> {
        let filter = match (&input.topic, input.pinned, input.archived) {
            (_, _, true) => MemoryFilter::Archived,
            (_, true, _) => MemoryFilter::Pinned,
            (Some(topic), _, _) => MemoryFilter::Topic(TopicName::new(topic)?),
            (None, false, false) => MemoryFilter::Active,
        };
        self.memories.summaries(&filter)
    }

    /// Pinned memories and topics for the session start.
    pub fn session_index(&self) -> Result<SessionIndex, AppError> {
        Ok(SessionIndex {
            pinned: self.memories.summaries(&MemoryFilter::Pinned)?,
            topics: self.topics.list()?,
            budget: self.settings.load()?.index_budget,
        })
    }
}
