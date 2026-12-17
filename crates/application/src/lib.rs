//! Use cases and ports of rustymem-db.

mod autosave;
mod backup;
mod credentials;
mod error;
mod memories;
mod migration;
mod ports;
mod search;
mod settings;
mod topics;
mod transaction;
mod transfer;
mod views;

pub use autosave::{ObserveInput, ObserveTranscript, PruneSessions};
pub use backup::{BackupDatabase, DailyBackupOutcome, RunDailyBackup};
pub use credentials::{
    CredentialQueries, ExecInput, ExecWithSecret, ProbeKeychain, RemoveCredential, SaveCredential,
    SaveCredentialInput,
};
pub use error::{AppError, BundleFailure, Entity};
pub use memories::{
    AddMemory, AddMemoryInput, AppendMemory, ChangeMemoryStatus, EditMemory, EditMemoryInput,
    IndexQueries, ListInput, MemoryQueries, StatusChange,
};
pub use migration::{ExportMigration, ImportMigration, MigrationImportInput};
pub use ports::{
    BackupFolder, Clock, CredentialRepository, DatabaseBackup, MemoryRepository, MemorySink,
    MemorySource, MigrationArchive, ProgramRunner, SearchIndex, SecretVault, SessionRepository,
    SettingsRepository, SignatureInspector, TopicRepository, TranscriptReader, UnitOfWork,
};
pub use search::{Search, SearchInput};
pub use settings::{ChangeSetting, SettingsQuery};
pub use topics::{DescribeTopic, TopicQueries};
pub use transfer::{ExportMemories, ImportInput, ImportMemories, ImportReport, Skipped};
pub use views::{
    BinarySignature, ExportBundle, ExportedMigration, FolderIndex, ImportedMigration,
    KeychainProbe, MemoryFilter, MemorySummary, MigrationPayload, MigrationSecret, ProbeStep,
    RawMapping, RawMemory, SearchQuery, SearchResults, SessionIndex, SessionState, TopicContents,
    TopicSummary, TranscriptDelta,
};
