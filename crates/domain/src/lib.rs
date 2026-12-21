//! Domain of rustymem-db: values that only exist valid and the rules that decide with them.

mod agent_policy;
mod autosave;
mod backup;
mod credential;
mod error;
mod exec_policy;
mod folder;
mod host_keys;
mod http;
mod memory;
mod passphrase;
mod search;
mod secret_access;
mod settings;
mod shell;
mod text;
mod time;

pub use agent_policy::{AgentVerdict, agent_verdict};
pub use autosave::{
    Activity, AutosaveDecision, AutosaveMode, AutosavePolicy, Moment, ReminderLimit,
    ReminderThreshold, SessionId, SessionProgress, ToolCall,
};
pub use backup::{
    BackupDir, BackupKeep, BackupOwner, BackupPolicy, DailyBackupName, backups_are_stale,
    expired_backups,
};
pub use credential::{
    Binding, Credential, CredentialKind, CredentialName, DEFAULT_SECRET_VARIABLE, EnvVarName, Host,
    Port, SECRET_MAX_BYTES, SecretState, SecretValue, Username,
};
pub use error::{DomainError, Field, Reason};
pub use exec_policy::refused_program;
pub use folder::topic_for_folder;
pub use host_keys::{HostKeys, host_key_bytes};
pub use http::{HeaderLine, HttpAuth, HttpMethod, HttpPath, https_url};
pub use memory::{Memory, MemoryKind, Pin, Status, UnusedDays};
pub use passphrase::Passphrase;
pub use search::{ResultLimit, SearchText};
pub use secret_access::{
    CommandLine, RevealConfirm, SECRET_LOG_KEEP, SecretAction, SecretOutcome, SecretRequest,
    SecretUse,
};
pub use settings::{ApprovalWindow, IndexBudget, SettingKey, Settings};
pub use text::{Body, Description, MemoryName, TopicName};
pub use time::Timestamp;
