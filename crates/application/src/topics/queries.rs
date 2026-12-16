//! Topic reads.

use rustymem_domain::TopicName;

use crate::error::{AppError, Entity};
use crate::ports::{CredentialRepository, MemoryRepository, TopicRepository};
use crate::views::{MemoryFilter, TopicContents, TopicSummary};

/// Reads topics and what they hold.
pub struct TopicQueries<'a> {
    topics: &'a dyn TopicRepository,
    memories: &'a dyn MemoryRepository,
    credentials: &'a dyn CredentialRepository,
}

impl<'a> TopicQueries<'a> {
    /// Wires the queries.
    #[must_use]
    pub fn new(
        topics: &'a dyn TopicRepository,
        memories: &'a dyn MemoryRepository,
        credentials: &'a dyn CredentialRepository,
    ) -> Self {
        Self {
            topics,
            memories,
            credentials,
        }
    }

    /// Every topic with its counts.
    pub fn list(&self) -> Result<Vec<TopicSummary>, AppError> {
        self.topics.list()
    }

    /// The memories and credentials of one topic.
    pub fn contents(&self, name: &str) -> Result<TopicContents, AppError> {
        let name = TopicName::new(name)?;
        let topic = self
            .topics
            .list()?
            .into_iter()
            .find(|topic| topic.name == name)
            .ok_or_else(|| AppError::NotFound {
                entity: Entity::Topic,
                name: name.as_str().to_owned(),
            })?;
        Ok(TopicContents {
            memories: self
                .memories
                .summaries(&MemoryFilter::Topic(name.clone()))?,
            credentials: self.credentials.list(Some(&name))?,
            topic,
        })
    }
}
