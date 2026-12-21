//! Adapters of rustymem-db: SQLite storage, system keychain, approval prompts, Markdown files
//! and transcripts.

#[cfg(unix)]
mod agent;
mod approval;
mod backup_files;
mod clock;
mod entries;
#[cfg(debug_assertions)]
mod folder_vault;
mod integrity;
mod keychain;
mod markdown;
mod migration;
mod paths;
mod private_files;
mod programs;
mod receiving;
mod signature;
mod sqlite;
mod stemmer;
mod transcript;
mod transcript_file;
mod versioned_vault;

#[cfg(unix)]
pub use agent::{AGENT_VARIABLE, AgentServer, CALLER_AGENT, CALLER_VARIABLE, forward_to_agent};
pub use approval::{ApprovalChannels, ApprovalWording, SystemApprover};
pub use backup_files::BackupFiles;
pub use clock::SystemClock;
pub use entries::{EntryStore, SHARED_SERVICE};
#[cfg(debug_assertions)]
pub use folder_vault::FolderVault;
pub use integrity::{SEAL_SERVICE, SealKeeper};
pub use keychain::KeyringVault;
pub use markdown::MarkdownFiles;
pub use migration::BundleFiles;
pub use paths::{default_agent_socket, default_database_path};
#[cfg(unix)]
pub use programs::answer_askpass;
pub use programs::{ChildPrograms, is_old_handover_scratch};
pub use receiving::ReceivingEntries;
pub use signature::CodesignInspector;
pub use sqlite::SqliteStore;
pub use transcript::JsonlTranscripts;
pub use versioned_vault::{EntryMaker, VersionedVault};
