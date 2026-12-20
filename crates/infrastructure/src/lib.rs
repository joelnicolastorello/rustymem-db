//! Adapters of rustymem-db: SQLite storage, system keychain, approval prompts, Markdown files
//! and transcripts.

#[cfg(unix)]
mod agent;
mod approval;
mod backup_files;
mod clock;
#[cfg(debug_assertions)]
mod folder_vault;
mod integrity;
mod keychain;
mod markdown;
mod migration;
mod paths;
mod programs;
mod signature;
mod sqlite;
mod transcript;

#[cfg(unix)]
pub use agent::{AGENT_VARIABLE, AgentServer, CALLER_AGENT, CALLER_VARIABLE, forward_to_agent};
pub use approval::{ApprovalChannels, ApprovalWording, SystemApprover};
pub use backup_files::BackupFiles;
pub use clock::SystemClock;
#[cfg(debug_assertions)]
pub use folder_vault::FolderVault;
pub use integrity::{SEAL_SERVICE, SealKeeper};
pub use keychain::KeyringVault;
pub use markdown::MarkdownFiles;
pub use migration::BundleFiles;
pub use paths::{default_agent_socket, default_database_path};
pub use programs::ChildPrograms;
#[cfg(unix)]
pub use programs::answer_askpass;
pub use signature::CodesignInspector;
pub use sqlite::SqliteStore;
pub use transcript::JsonlTranscripts;
