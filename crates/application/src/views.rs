//! Read models and raw records that cross the application boundary.

use std::fmt;
use std::path::PathBuf;

use rustymem_domain::{
    Activity, Credential, CredentialName, Description, EnvVarName, Host, IndexBudget, Memory,
    MemoryKind, MemoryName, Pin, Port, ResultLimit, SearchText, SecretValue, SessionProgress,
    Status, Timestamp, TopicName, Username,
};

/// One line of a memory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySummary {
    pub name: MemoryName,
    pub topic: TopicName,
    pub kind: MemoryKind,
    pub description: Description,
    pub pin: Pin,
    pub status: Status,
}

/// Which memories a listing shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryFilter {
    Active,
    Pinned,
    Topic(TopicName),
    Archived,
    /// Active memories of a topic, most recently updated first.
    RecentInTopic(TopicName),
    /// Active, non-pinned memories last read, or never read and last updated, before a moment;
    /// oldest first.
    Unused {
        before: Timestamp,
    },
}

/// A topic with how many active memories and credentials it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicSummary {
    pub name: TopicName,
    pub description: Option<Description>,
    pub memories: u32,
    pub credentials: u32,
}

/// Everything stored under one topic.
#[derive(Debug, Clone)]
pub struct TopicContents {
    pub topic: TopicSummary,
    pub memories: Vec<MemorySummary>,
    pub credentials: Vec<Credential>,
}

/// The names kept under the topic that matches the working folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FolderIndex {
    pub topic: TopicName,
    pub memories: Vec<MemoryName>,
    pub credentials: Vec<CredentialName>,
}

/// What a session starts with: pinned rules, what is kept for the folder and the map of topics.
#[derive(Debug, Clone)]
pub struct SessionIndex {
    pub pinned: Vec<MemorySummary>,
    pub here: Option<FolderIndex>,
    pub topics: Vec<TopicSummary>,
    pub budget: IndexBudget,
}

/// A validated search request.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub text: SearchText,
    pub topic: Option<TopicName>,
    pub limit: ResultLimit,
}

/// Search hits, best first.
#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub memories: Vec<MemorySummary>,
    pub credentials: Vec<Credential>,
}

/// Hook bookkeeping of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionState {
    pub offset: u64,
    pub progress: SessionProgress,
}

/// Activity read from a transcript since an offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TranscriptDelta {
    pub activity: Activity,
    pub next_offset: u64,
}

/// A memory file as read from disk, before validation.
#[derive(Debug, Clone, Default)]
pub struct RawMemory {
    pub file: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub kind: Option<String>,
    pub topic: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    pub body: String,
}

/// One line of an import map: the topic of a memory and whether it is pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMapping {
    pub name: String,
    pub topic: String,
    pub pinned: bool,
}

/// What an export writes.
#[derive(Debug, Clone)]
pub struct ExportBundle {
    pub memories: Vec<Memory>,
    pub topics: Vec<TopicSummary>,
    pub credentials: Vec<Credential>,
}

/// Step of the keychain round trip that `doctor` runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProbeStep {
    Store,
    Read,
    Delete,
    Match,
}

/// Result of the keychain round trip.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeychainProbe {
    Working,
    Failed { step: ProbeStep, detail: String },
}

/// Who signed the running binary.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinarySignature {
    /// Signed with an identity that has a team identifier.
    Team(String),
    /// Signed without an identity, so the keychain trusts the exact build only.
    AdHoc,
    /// The signature could not be read.
    Unknown,
    /// This system has no code signatures to check.
    NotApplicable,
}

/// One keychain secret that travels in a migration bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MigrationSecret {
    pub name: CredentialName,
    pub secret: SecretValue,
}

/// What a migration bundle carries: the secrets and an image of the database.
pub struct MigrationPayload {
    pub secrets: Vec<MigrationSecret>,
    pub database: Vec<u8>,
}

impl fmt::Debug for MigrationPayload {
    // Counts only, so a log never holds the image or a secret.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("MigrationPayload")
            .field("secrets", &self.secrets.len())
            .field("database_bytes", &self.database.len())
            .finish()
    }
}

/// Outcome of writing a migration bundle.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExportedMigration {
    pub secrets: usize,
    pub file_bytes: u64,
}

/// Outcome of restoring a migration bundle.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImportedMigration {
    pub secrets: usize,
    pub database_bytes: usize,
    /// Where the previous database was copied, when `--replace` replaced one.
    pub safety_copy: Option<PathBuf>,
}

/// How `cred exec` hands the secret to the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SecretDelivery {
    /// In one environment variable.
    Variable(EnvVarName),
    /// On standard input, followed by a newline; the program reads nothing else there.
    StandardInput,
}

/// What `cred handover` did: the credentials whose secret the new build now holds, and those
/// it could not take, which stay with this build.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct HandedOver {
    pub moved: Vec<CredentialName>,
    pub failed: Vec<CredentialName>,
}

/// Where `rustymem ssh` logs in: the credential's stored host, port and user.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SshTarget {
    pub host: Host,
    pub port: Option<Port>,
    pub username: Option<Username>,
}

/// Where `cred show --reveal` would print the secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    /// Standard input and output are a terminal: a person reads it.
    Terminal,
    /// The output goes to a pipe or a file, where an assistant or a program would read it.
    Captured,
}

/// The answer to a request for a secret.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Approval {
    Granted,
    /// Refused, timed out or closed without an answer.
    Denied,
    /// There was no terminal and no dialog to ask with.
    Unavailable,
}
