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
mod vault;
mod views;

pub use autosave::{ObserveInput, ObserveTranscript, PruneSessions};
pub use backup::{BackupDatabase, DailyBackupOutcome, RunDailyBackup};
pub use credentials::{
    BindCredential, CredentialQueries, ExecInput, ExecWithSecret, HandOverSecrets, HandoverPorts,
    HttpInput, HttpWithSecret, MoveSharedSecrets, PinHostKeys, PinSource, ProbeKeychain,
    ReceiveSecret, RemoveCredential, RevealSecret, SaveCredential, SaveCredentialInput, SealState,
    SecretGate, SecretLogQuery, SecretNamespace, SshInput, SshWithSecret, handover_receipt,
};
pub use error::{AppError, BundleFailure, Entity, Refusal};
pub use memories::{
    AddMemory, AddMemoryInput, AppendMemory, ChangeMemoryStatus, EditMemory, EditMemoryInput,
    IndexQueries, LONG_MEMORY_BYTES, ListInput, LongMemory, MAX_SHOWN_NAMES, MemoryQueries,
    StatusChange, memory_index,
};
pub use migration::{
    ExportMigration, ImportMigration, MigrationExportPorts, MigrationImportInput,
    MigrationImportPorts,
};
pub use ports::{
    AddressedEntries, ApprovalGrants, Approver, BackupFolder, Clock, CredentialRepository,
    CredentialSecrets, DatabaseBackup, HostKeyScanner, HttpClient, IntegrityGuard,
    MemoryRepository, MemorySink, MemorySource, MigrationArchive, ProgramRunner, SearchIndex,
    SecretReader, SecretReceiver, SecretUseLog, SecretVault, SessionRepository, SettingsRepository,
    SignatureInspector, SshConnector, TopicRepository, TranscriptReader, UnitOfWork,
};
pub use search::{Search, SearchInput};
pub use settings::{ChangeSetting, SettingsQuery};
pub use topics::{DescribeTopic, TopicQueries};
pub use transfer::{ExportMemories, ImportInput, ImportMemories, ImportReport, Skipped};
pub use vault::{BuildId, EntryAddress, SecretSlot, StagedSecret, VaultSummary};
pub use views::{
    Approval, BinarySignature, ExportBundle, ExportedMigration, FolderIndex, HandedOver,
    HttpRequest, ImportedMigration, Integrity, KeychainProbe, LogChain, MemoryFilter,
    MemorySummary, MigrationPayload, MigrationSecret, Pinned, ProbeStep, RawMapping, RawMemory,
    Screen, SearchQuery, SearchResults, SearchScope, SecretDelivery, SessionIndex, SessionState,
    SshTarget, TopicContents, TopicSummary, TranscriptDelta,
};
