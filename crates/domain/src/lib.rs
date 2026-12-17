//! Domain of rustymem-db: values that only exist valid and the rules that decide with them.

mod autosave;
mod backup;
mod credential;
mod error;
mod memory;
mod search;
mod settings;
mod text;
mod time;

pub use autosave::{
    Activity, AutosaveDecision, AutosaveMode, AutosavePolicy, ReminderLimit, ReminderThreshold,
    SessionId, SessionProgress, StopState,
};
pub use backup::{BackupDir, BackupKeep, BackupPolicy, DailyBackupName, expired_backups};
pub use credential::{
    Credential, CredentialKind, CredentialName, Host, Port, SecretState, SecretValue, Username,
};
pub use error::{DomainError, Field, Reason};
pub use memory::{Memory, MemoryKind, Pin, Status};
pub use search::{ResultLimit, SearchText};
pub use settings::{IndexBudget, SettingKey, Settings};
pub use text::{Body, Description, MemoryName, TopicName};
pub use time::Timestamp;
