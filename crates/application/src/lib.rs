//! Use cases and ports of rustymem-db.

mod autosave;
mod backup;
mod credentials;
mod error;
mod memories;
mod ports;
mod search;
mod settings;
mod topics;
mod transaction;
mod transfer;
mod views;

pub use autosave::{ObserveStop, PruneSessions, StopInput};
pub use backup::{BackupDatabase, DailyBackupOutcome, RunDailyBackup};
pub use credentials::{CredentialQueries, RemoveCredential, SaveCredential, SaveCredentialInput};
pub use error::{AppError, Entity};
pub use memories::{
    AddMemory, AddMemoryInput, AppendMemory, ChangeMemoryStatus, EditMemory, EditMemoryInput,
    ListInput, MemoryQueries, StatusChange,
};
pub use ports::{
    BackupFolder, Clock, CredentialRepository, DatabaseBackup, MemoryRepository, MemorySink,
    MemorySource, SearchIndex, SecretVault, SessionRepository, SettingsRepository, TopicRepository,
    TranscriptReader, UnitOfWork,
};
pub use search::{Search, SearchInput};
pub use settings::{ChangeSetting, SettingsQuery};
pub use topics::{DescribeTopic, TopicQueries};
pub use transfer::{ExportMemories, ImportInput, ImportMemories, ImportReport, Skipped};
pub use views::{
    ExportBundle, MemoryFilter, MemorySummary, RawMapping, RawMemory, SearchQuery, SearchResults,
    SessionIndex, SessionState, TopicContents, TopicSummary, TranscriptDelta,
};
