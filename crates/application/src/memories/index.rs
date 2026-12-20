//! The index a session starts with.

use std::path::Path;

use rustymem_domain::{TopicName, topic_for_folder};

use crate::error::AppError;
use crate::ports::{CredentialRepository, MemoryRepository, SettingsRepository, TopicRepository};
use crate::views::{FolderIndex, MemoryFilter, SessionIndex, TopicSummary};

/// Builds the index for an interface that may see memories only (MCP): pinned memories and the
/// topics that hold active memories, with no credential count, name or credential-only topic.
pub fn memory_index(
    memories: &dyn MemoryRepository,
    topics: &dyn TopicRepository,
    settings: &dyn SettingsRepository,
) -> Result<SessionIndex, AppError> {
    let topics = topics
        .list()?
        .into_iter()
        .filter(|topic| topic.memories > 0)
        .map(|topic| TopicSummary {
            credentials: 0,
            ..topic
        })
        .collect();
    Ok(SessionIndex {
        pinned: memories.summaries(&MemoryFilter::Pinned)?,
        here: None,
        topics,
        budget: settings.load()?.index_budget,
    })
}

/// Builds the session index.
pub struct IndexQueries<'a> {
    memories: &'a dyn MemoryRepository,
    topics: &'a dyn TopicRepository,
    credentials: &'a dyn CredentialRepository,
    settings: &'a dyn SettingsRepository,
}

impl<'a> IndexQueries<'a> {
    /// Wires the queries.
    #[must_use]
    pub fn new(
        memories: &'a dyn MemoryRepository,
        topics: &'a dyn TopicRepository,
        credentials: &'a dyn CredentialRepository,
        settings: &'a dyn SettingsRepository,
    ) -> Self {
        Self {
            memories,
            topics,
            credentials,
            settings,
        }
    }

    /// Pinned memories, topics and, for a working folder, the names kept under its topic.
    pub fn session_index(&self, folder: Option<&Path>) -> Result<SessionIndex, AppError> {
        let topics = self.topics.list()?;
        let here = match folder {
            Some(folder) => {
                let filled: Vec<TopicName> = topics
                    .iter()
                    .filter(|topic| topic.memories + topic.credentials > 0)
                    .map(|topic| topic.name.clone())
                    .collect();
                topic_for_folder(folder, &filled)
                    .map(|topic| self.folder_index(topic))
                    .transpose()?
            }
            None => None,
        };
        Ok(SessionIndex {
            pinned: self.memories.summaries(&MemoryFilter::Pinned)?,
            here,
            topics,
            budget: self.settings.load()?.index_budget,
        })
    }

    // Names of the active memories, newest first, and of the credentials of a topic.
    fn folder_index(&self, topic: &TopicName) -> Result<FolderIndex, AppError> {
        let memories = self
            .memories
            .summaries(&MemoryFilter::RecentInTopic(topic.clone()))?;
        let credentials = self.credentials.list(Some(topic))?;
        Ok(FolderIndex {
            topic: topic.clone(),
            memories: memories.into_iter().map(|memory| memory.name).collect(),
            credentials: credentials.into_iter().map(|c| c.name).collect(),
        })
    }
}
