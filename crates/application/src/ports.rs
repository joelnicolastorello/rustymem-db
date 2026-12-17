//! Ports: what the use cases need from the outside world.

use std::path::Path;

use rustymem_domain::{
    Credential, CredentialName, DailyBackupName, Description, Memory, MemoryName, SecretValue,
    SessionId, SettingKey, Settings, Timestamp, TopicName,
};

use crate::error::AppError;
use crate::views::{
    ExportBundle, MemoryFilter, MemorySummary, RawMapping, RawMemory, SearchQuery, SearchResults,
    SessionState, TopicSummary, TranscriptDelta,
};

/// Stored memories.
pub trait MemoryRepository {
    /// Finds a memory by name, archived or not.
    fn find(&self, name: &MemoryName) -> Result<Option<Memory>, AppError>;
    /// Inserts a new memory; a taken name fails with `AlreadyExists`.
    fn insert(&self, memory: &Memory) -> Result<(), AppError>;
    /// Replaces every field of an existing memory except its creation time.
    fn update(&self, memory: &Memory) -> Result<(), AppError>;
    /// Deletes a memory for good.
    fn purge(&self, name: &MemoryName) -> Result<(), AppError>;
    /// Lists the summaries that match a filter, ordered by topic and name.
    fn summaries(&self, filter: &MemoryFilter) -> Result<Vec<MemorySummary>, AppError>;
    /// Every memory with its body, for export.
    fn all(&self) -> Result<Vec<Memory>, AppError>;
}

/// Stored topics.
pub trait TopicRepository {
    /// Creates the topic when it does not exist.
    fn ensure(&self, name: &TopicName, now: Timestamp) -> Result<(), AppError>;
    /// Creates or updates the topic with a description.
    fn describe(
        &self,
        name: &TopicName,
        text: &Description,
        now: Timestamp,
    ) -> Result<(), AppError>;
    /// Every topic with its counts, ordered by name.
    fn list(&self) -> Result<Vec<TopicSummary>, AppError>;
}

/// Full-text search over memories and credentials.
pub trait SearchIndex {
    /// Returns the best hits for a query.
    fn search(&self, query: &SearchQuery) -> Result<SearchResults, AppError>;
}

/// Stored credential metadata, without secrets.
pub trait CredentialRepository {
    /// Finds a credential by name.
    fn find(&self, name: &CredentialName) -> Result<Option<Credential>, AppError>;
    /// Inserts or replaces a credential.
    fn upsert(&self, credential: &Credential) -> Result<(), AppError>;
    /// Deletes a credential.
    fn delete(&self, name: &CredentialName) -> Result<(), AppError>;
    /// Lists credentials, optionally of one topic, ordered by name.
    fn list(&self, topic: Option<&TopicName>) -> Result<Vec<Credential>, AppError>;
}

/// The operating system keychain.
pub trait SecretVault {
    /// Saves or replaces a secret.
    fn store(&self, name: &CredentialName, secret: &SecretValue) -> Result<(), AppError>;
    /// Reads a secret; `None` when there is none.
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError>;
    /// Deletes a secret; a missing one is not an error.
    fn delete(&self, name: &CredentialName) -> Result<(), AppError>;
    /// Checks that the keychain answers.
    fn check(&self) -> Result<(), AppError>;
}

/// Stored settings.
pub trait SettingsRepository {
    /// Current settings, with defaults for what was never set.
    fn load(&self) -> Result<Settings, AppError>;
    /// Saves one setting.
    fn store(&self, key: SettingKey, settings: &Settings) -> Result<(), AppError>;
}

/// Hook bookkeeping per assistant session.
pub trait SessionRepository {
    /// State of a session; the default one when it is new.
    fn load(&self, session: &SessionId) -> Result<SessionState, AppError>;
    /// Saves the state of a session.
    fn save(
        &self,
        session: &SessionId,
        state: &SessionState,
        now: Timestamp,
    ) -> Result<(), AppError>;
    /// Deletes sessions untouched since a moment; returns how many.
    fn prune(&self, older_than: Timestamp) -> Result<u64, AppError>;
}

/// Reads assistant transcripts.
pub trait TranscriptReader {
    /// Counts the tool calls after a byte offset, in order, with their shell commands.
    fn read_since(&self, path: &Path, offset: u64) -> Result<TranscriptDelta, AppError>;
}

/// Reads memory files for import.
pub trait MemorySource {
    /// Every memory file of a folder.
    fn read_dir(&self, dir: &Path) -> Result<Vec<RawMemory>, AppError>;
    /// An import map file.
    fn read_mapping(&self, file: &Path) -> Result<Vec<RawMapping>, AppError>;
}

/// Writes memory files for export.
pub trait MemorySink {
    /// Writes a bundle into a new or empty folder, so no file of an older export stays behind;
    /// a folder that holds files fails with `AlreadyExists`. Returns how many files it wrote.
    fn write(&self, dir: &Path, bundle: &ExportBundle) -> Result<u32, AppError>;
}

/// Consistent copies of the whole database.
pub trait DatabaseBackup {
    /// Writes a copy to a new file, creating its folder; an existing file fails with `AlreadyExists`.
    fn copy_to(&self, file: &Path) -> Result<(), AppError>;
}

/// The folder that holds the automatic daily backups.
pub trait BackupFolder {
    /// The daily backups in the folder, ignoring every other file; none when it does not exist.
    fn daily_backups(&self, dir: &Path) -> Result<Vec<DailyBackupName>, AppError>;
    /// Deletes one daily backup.
    fn remove(&self, dir: &Path, name: &DailyBackupName) -> Result<(), AppError>;
}

/// Runs several writes as one transaction.
pub trait UnitOfWork {
    /// Commits when the operation succeeds and rolls back when it fails.
    fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError>;
}

/// Current time.
pub trait Clock {
    /// Now.
    fn now(&self) -> Timestamp;
}
