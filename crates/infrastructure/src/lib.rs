//! Adapters of rustymem-db: SQLite storage, system keychain, Markdown files and transcripts.

mod backup_files;
mod clock;
mod keychain;
mod markdown;
mod paths;
mod sqlite;
mod transcript;

pub use backup_files::BackupFiles;
pub use clock::SystemClock;
pub use keychain::KeyringVault;
pub use markdown::MarkdownFiles;
pub use paths::default_database_path;
pub use sqlite::SqliteStore;
pub use transcript::JsonlTranscripts;
