//! Ports: what the use cases need from the outside world.

use std::ffi::{OsStr, OsString};
use std::path::Path;

use rustymem_domain::{
    Credential, CredentialName, DailyBackupName, Description, Host, HostKeys, Memory, MemoryName,
    Passphrase, Port, ResultLimit, SecretAction, SecretRequest, SecretUse, SecretValue, SessionId,
    SettingKey, Settings, Timestamp, TopicName,
};

use crate::error::AppError;
use crate::vault::{BuildId, EntryAddress, SecretSlot, StagedSecret, VaultSummary};
use crate::views::{
    Approval, BinarySignature, ExportBundle, HttpRequest, Integrity, LogChain, MemoryFilter,
    MemorySummary, MigrationPayload, RawMapping, RawMemory, SearchQuery, SearchResults,
    SecretDelivery, SessionState, SshTarget, TopicSummary, TranscriptDelta,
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
    /// Counts one read of each memory at a moment and returns how many rows it counted; a name
    /// that does not exist counts nothing.
    fn record_reads(&self, names: &[MemoryName], at: Timestamp) -> Result<usize, AppError>;
    /// Every memory with its body, for export.
    fn all(&self) -> Result<Vec<Memory>, AppError>;
    /// Active memories whose body is longer than `bytes`, longest first, with their length;
    /// bodies are not loaded.
    fn longer_than(&self, bytes: usize) -> Result<Vec<(MemoryName, usize)>, AppError>;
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

/// One keychain service with one plain entry per name: the `doctor` probe and the seal key.
pub trait SecretVault {
    /// Saves or replaces a secret.
    fn store(&self, name: &CredentialName, secret: &SecretValue) -> Result<(), AppError>;
    /// Reads a secret; `None` when there is none.
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError>;
    /// Deletes a secret; a missing one is not an error.
    fn delete(&self, name: &CredentialName) -> Result<(), AppError>;
}

/// Reads the current secret of a credential (decision 0029).
pub trait SecretReader {
    /// The current secret; `None` when its entry is not there.
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError>;
    /// Where the current secret is kept; every new secret gets a new version, so two equal
    /// slots mean the secret did not change in between.
    fn current(&self, name: &CredentialName) -> Result<SecretSlot, AppError>;
}

/// Credential secrets in versioned keychain entries of this database's own namespace: a new
/// secret is written to an entry of its own first, made current inside the transaction of the
/// change, and the entry it replaces is deleted after the commit, so a failed or cut change
/// never touches the secret in use (decision 0029).
pub trait CredentialSecrets: SecretReader {
    /// Records a new version as pending, in a step committed on its own, without writing it;
    /// for an entry another build writes. Outside any transaction.
    fn reserve(&self, name: &CredentialName) -> Result<StagedSecret, AppError>;
    /// Reserves a version and writes the secret to its entry, read back to check it. Outside any
    /// transaction.
    fn stage(&self, name: &CredentialName, secret: &SecretValue) -> Result<StagedSecret, AppError>;
    /// Inside the transaction of the change: makes a staged version current and marks the one it
    /// replaces for deletion. `Conflict` when the version is no longer pending (collected after
    /// a cut) or `replaces` no longer holds.
    fn adopt(&self, staged: &StagedSecret) -> Result<(), AppError>;
    /// Inside the transaction of the change: marks the current secret of a credential for
    /// deletion.
    fn retire(&self, name: &CredentialName) -> Result<(), AppError>;
    /// After a change failed: deletes a staged version that was never adopted.
    fn discard(&self, staged: &StagedSecret) -> Result<(), AppError>;
    /// Outside any transaction: deletes the entries marked for deletion and the staged ones a
    /// cut left behind; returns how many could not be deleted yet (a later run tries again).
    fn settle(&self) -> Result<usize, AppError>;
    /// The namespace and what is left to move or clean.
    fn summary(&self) -> Result<VaultSummary, AppError>;
    /// Records this database file as where its namespace lives, after the file moved; a copy
    /// claimed beside its original would delete entries the original still uses.
    fn claim_here(&self) -> Result<(), AppError>;
}

/// Starts programs for `cred exec`.
pub trait ProgramRunner {
    /// Runs a program with the secret in one environment variable or on its standard input;
    /// its output reaches ours with the secret hidden. Returns its exit code (128 plus the
    /// signal when a signal ended it).
    fn run(
        &self,
        program: &OsStr,
        args: &[OsString],
        delivery: &SecretDelivery,
        secret: &SecretValue,
    ) -> Result<u8, AppError>;
}

/// Logs in to a credential's own host with its password and runs one command there.
pub trait SshConnector {
    /// Runs `command` on `target` through ssh with a fixed command line that cannot start local
    /// programs, and a minimal environment; the password goes only to ssh's prompt and the
    /// output reaches ours with it hidden. Returns the exit code.
    fn run(
        &self,
        target: &SshTarget,
        command: &[OsString],
        secret: &SecretValue,
    ) -> Result<u8, AppError>;
}

/// Tells whether the security state (approval settings, credential destinations and bindings,
/// remembered approvals and the newest log entry) is the one rustymem last sealed with its own
/// key, so an edit of the database file outside rustymem is noticed (decision 0025).
pub trait IntegrityGuard {
    /// The state of the seal when the command started.
    fn integrity(&self) -> Result<Integrity, AppError>;
    /// Seals the current state as the owner's, making a key when there is none; only after the
    /// owner approved (`cred seal`).
    fn reseal(&self) -> Result<(), AppError>;
    /// Whether each log entry still follows the one before it.
    fn log_chain(&self) -> Result<LogChain, AppError>;
    /// Forgets the seal and deletes its key, after `cred handover` gave every secret to a new
    /// build that cannot read this build's key.
    fn release(&self) -> Result<(), AppError>;
}

/// Sends one HTTPS request to a credential's own host through a fixed client that reads no
/// configuration and follows no redirect; the secret goes only into the request, and the reply
/// reaches us with it hidden. Returns the client's exit code.
pub trait HttpClient {
    fn send(&self, request: &HttpRequest, secret: &SecretValue) -> Result<u8, AppError>;
}

/// Reads a host's public ssh keys, for pinning.
pub trait HostKeyScanner {
    /// The keys the host offers, one `TYPE BASE64` per line.
    fn scan(&self, host: &Host, port: Option<Port>) -> Result<String, AppError>;
    /// The SHA256 fingerprint of each key, as ssh shows them; a key that cannot be read is an
    /// error, never an empty fingerprint.
    fn fingerprints(&self, keys: &HostKeys) -> Result<Vec<String>, AppError>;
}

/// Approvals that cover later uses of a credential for a while (`approval-window`).
pub trait ApprovalGrants {
    /// Remembers that `action` on `credential` is approved until `until`.
    fn grant(
        &self,
        credential: &CredentialName,
        action: SecretAction,
        until: Timestamp,
    ) -> Result<(), AppError>;
    /// Whether an approval still covers `action` on `credential` at `now`.
    fn covered(
        &self,
        credential: &CredentialName,
        action: SecretAction,
        now: Timestamp,
    ) -> Result<bool, AppError>;
}

/// Gives secrets to another build of rustymem, which stores each one as its own.
pub trait SecretReceiver {
    /// The build at `binary`, by the hash of its file.
    fn identify(&self, binary: &Path) -> Result<BuildId, AppError>;
    /// Runs `binary` to write the secret of `name` to the entry reserved at `at`, or to the
    /// shared service of rustymem 0.8 and older (`None`); it succeeds only when that build
    /// stored the secret there and read it back.
    fn receive(
        &self,
        binary: &Path,
        name: &CredentialName,
        at: Option<&EntryAddress>,
        secret: &SecretValue,
    ) -> Result<(), AppError>;
}

/// Keychain entries addressed directly, for the receiving side of `cred handover`: the version
/// another build reserved, or the shared service of rustymem 0.8 and older (`None`) when the
/// sender is that old.
pub trait AddressedEntries {
    /// Writes a secret, never over an existing versioned entry.
    fn write(
        &self,
        name: &CredentialName,
        at: Option<&EntryAddress>,
        secret: &SecretValue,
    ) -> Result<(), AppError>;
    /// Reads an entry back; `None` when there is none.
    fn read(
        &self,
        name: &CredentialName,
        at: Option<&EntryAddress>,
    ) -> Result<Option<SecretValue>, AppError>;
}

/// Asks the person at the computer whether a secret may be handed out.
pub trait Approver {
    /// Asks once; a refusal, a timeout or a closed question is `Denied`, and no way to ask at
    /// all is `Unavailable`. `reuse_minutes` above 0 says the approval will also cover the same
    /// use of the same credential for that many minutes, and the question must say so.
    fn ask(&self, request: &SecretRequest, reuse_minutes: u32) -> Approval;
}

/// The local log of requests for secrets; it never holds a secret.
pub trait SecretUseLog {
    /// Adds an entry and drops the oldest beyond `SECRET_LOG_KEEP`.
    fn record(&self, entry: &SecretUse) -> Result<(), AppError>;
    /// The newest entries, newest first.
    fn recent(&self, limit: ResultLimit) -> Result<Vec<SecretUse>, AppError>;
}

/// Tells who signed the running program.
pub trait SignatureInspector {
    /// The signature of the running binary.
    fn inspect(&self) -> BinarySignature;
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
    /// Saves the state of a session only if it is still `previous`; `false` when another run
    /// saved first, so the caller reads again instead of moving the session back.
    fn save(
        &self,
        session: &SessionId,
        previous: &SessionState,
        next: &SessionState,
        now: Timestamp,
    ) -> Result<bool, AppError>;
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
    /// A consistent copy of the whole database, as the bytes of a database file; outside any
    /// transaction.
    fn snapshot(&self) -> Result<Vec<u8>, AppError>;
    /// Checks an image without changing anything and returns the credentials it marks as having
    /// a stored secret; a bad image fails with `Bundle(DatabaseImage)`.
    fn inspect(&self, image: &[u8]) -> Result<Vec<CredentialName>, AppError>;
    /// A mark that changes whenever another process commits a write; two equal marks mean
    /// nobody else wrote in between.
    fn change_mark(&self) -> Result<i64, AppError>;
    /// Whether the database keeps a history a restore would lose: entries in the secret log or
    /// a seal. Autosave counters of assistant sessions are not history.
    fn holds_history(&self) -> Result<bool, AppError>;
    /// Replaces every row of the open database with the rows of a checked image, upgraded to
    /// this schema, inside the caller's transaction (or one of its own); remembered approvals
    /// and seals of the image are dropped. A bad image fails with `Bundle(DatabaseImage)` and
    /// changes nothing.
    fn restore(&self, image: &[u8]) -> Result<(), AppError>;
}

/// Encrypted migration bundles on disk.
pub trait MigrationArchive {
    /// Seals the payload with the passphrase into a new file, never overwriting one, and returns
    /// the size of the file; a failed write leaves no partial file.
    fn write(
        &self,
        file: &Path,
        payload: &MigrationPayload,
        passphrase: &Passphrase,
    ) -> Result<u64, AppError>;
    /// Opens a bundle; a wrong passphrase and a damaged file fail the same way.
    fn read(&self, file: &Path, passphrase: &Passphrase) -> Result<MigrationPayload, AppError>;
}

/// The folder that holds the automatic daily backups.
pub trait BackupFolder {
    /// The daily backups in the folder that pass the checks of a copy (a whole database of a
    /// known version, readable and sound), ignoring every other file; none when the folder does
    /// not exist.
    fn daily_backups(&self, dir: &Path) -> Result<Vec<DailyBackupName>, AppError>;
    /// The files named like daily backups that are not valid copies (cut, empty, damaged).
    fn damaged_backups(&self, dir: &Path) -> Result<Vec<DailyBackupName>, AppError>;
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
