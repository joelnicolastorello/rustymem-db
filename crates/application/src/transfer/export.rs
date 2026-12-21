//! Use case: export everything except secrets.

use std::path::Path;

use crate::error::AppError;
use crate::ports::{
    CredentialRepository, MemoryRepository, MemorySink, TopicRepository, UnitOfWork,
};
use crate::transaction::in_transaction;
use crate::views::ExportBundle;

/// Writes memories, topics and credential metadata as Markdown files.
pub struct ExportMemories<'a> {
    memories: &'a dyn MemoryRepository,
    topics: &'a dyn TopicRepository,
    credentials: &'a dyn CredentialRepository,
    sink: &'a dyn MemorySink,
    work: &'a dyn UnitOfWork,
}

impl<'a> ExportMemories<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        memories: &'a dyn MemoryRepository,
        topics: &'a dyn TopicRepository,
        credentials: &'a dyn CredentialRepository,
        sink: &'a dyn MemorySink,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        Self {
            memories,
            topics,
            credentials,
            sink,
            work,
        }
    }

    /// Exports into a folder and returns how many files were written; the three lists are read
    /// in one transaction, so they come from the same moment.
    pub fn execute(&self, dir: &Path) -> Result<u32, AppError> {
        let bundle = in_transaction(self.work, || {
            Ok(ExportBundle {
                memories: self.memories.all()?,
                topics: self.topics.list()?,
                credentials: self.credentials.list(None)?,
            })
        })?;
        self.sink.write(dir, &bundle)
    }
}
