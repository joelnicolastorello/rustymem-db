//! Use case: export everything except secrets.

use std::path::Path;

use crate::error::AppError;
use crate::ports::{CredentialRepository, MemoryRepository, MemorySink, TopicRepository};
use crate::views::ExportBundle;

/// Writes memories, topics and credential metadata as Markdown files.
pub struct ExportMemories<'a> {
    memories: &'a dyn MemoryRepository,
    topics: &'a dyn TopicRepository,
    credentials: &'a dyn CredentialRepository,
    sink: &'a dyn MemorySink,
}

impl<'a> ExportMemories<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        memories: &'a dyn MemoryRepository,
        topics: &'a dyn TopicRepository,
        credentials: &'a dyn CredentialRepository,
        sink: &'a dyn MemorySink,
    ) -> Self {
        Self {
            memories,
            topics,
            credentials,
            sink,
        }
    }

    /// Exports into a folder and returns how many files were written.
    pub fn execute(&self, dir: &Path) -> Result<u32, AppError> {
        let bundle = ExportBundle {
            memories: self.memories.all()?,
            topics: self.topics.list()?,
            credentials: self.credentials.list(None)?,
        };
        self.sink.write(dir, &bundle)
    }
}
