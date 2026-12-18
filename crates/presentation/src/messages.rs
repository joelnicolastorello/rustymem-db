//! Every text the user or the assistant reads, in one place.

use rustymem_application::{
    AppError, BinarySignature, BundleFailure, Entity, ExportedMigration, ImportedMigration,
    KeychainProbe, ProbeStep,
};
use rustymem_domain::{DomainError, Field, Reason};

mod secrets;

pub use secrets::{
    APPROVAL_ALLOW, APPROVAL_DENY, APPROVAL_TERMINAL_HINT, APPROVAL_TITLE, APPROVAL_YES,
    approval_question,
};
pub(crate) use secrets::{not_approved, secret_use_line};

/// Exit codes, shown after the help.
pub(crate) const EXIT_CODES: &str = "Exit codes: 0 ok, 1 failure, 2 usage, 3 not found, 4 already exists, 5 invalid value or unusable migration bundle, 6 secret not approved.";

pub(crate) const INDEX_PINNED: &str = "Pinned:";
pub(crate) const INDEX_TOPICS: &str = "Topics:";
pub(crate) const INDEX_ELLIPSIS: &str = "\u{2026}";
pub(crate) const INDEX_FOOTER: &str = "Use: rustymem find <words> | show <name>... | topics show <topic> | cred show <name> [--reveal]. Save with skill rustymem-db:save (add/append).";
pub(crate) const NO_MATCHES: &str = "No matches. Try other words or `rustymem topics`.";
pub(crate) const NOTHING_LISTED: &str = "Nothing to list.";
pub(crate) const SECRET_STORED: &str = "in keychain (--reveal prints it)";
pub(crate) const SECRET_ABSENT: &str = "none";
const KEYCHAIN_OK: &str = "keychain: ok (store, read and delete)";
const SANDBOX_HINT: &str = "the system keychain may be out of reach from this sandbox; run this command outside the sandbox";
pub(crate) const BACKUPS_OFF: &str =
    "daily backups: off (turn on with rustymem config set backup-dir FOLDER)\n";
pub(crate) const KEPT_HINT: &str =
    "Kept memories were already stored; add --replace to overwrite them.\n";
/// No home folder to hold the default database.
pub const NO_HOME: &str = "no home folder found; pass --db FILE or set RUSTYMEM_DB";

/// Nudge given as context at a prompt after a stretch of work without saving.
pub(crate) const AUTOSAVE_REMINDER: &str = "rustymem: the last stretch of work saved nothing to memory. While you handle this message, save what is durable and not stored yet (decisions, user preferences, project state, where things live, new credentials with `rustymem cred add`), following skill rustymem-db:save. Skip what code, git or docs already record. If nothing qualifies, ignore this note and do not mention it.";

/// Nudge added to the index after a compaction that followed work without saving.
pub(crate) const AUTOSAVE_AFTER_COMPACTION: &str = "\nrustymem: the context was just compacted after work that saved nothing to memory. If the summary above holds durable facts not stored yet, save them now following skill rustymem-db:save; otherwise ignore this note.\n";

/// First line of the session index.
pub(crate) fn index_header(memories: u32, topics: usize) -> String {
    format!(
        "rustymem memory: {memories} memories in {topics} topics. Look things up here before asking the user."
    )
}

/// Names kept under the topic of the working folder.
pub(crate) fn index_here(topic: &str, names: &str) -> String {
    format!("Here ({topic}): {names}")
}

/// Line that tells how many index lines did not fit.
pub(crate) fn index_more(hidden: usize) -> String {
    format!("(+{hidden} more lines: rustymem list --pinned / rustymem topics)")
}

/// Line that warns that the pinned memories alone exceed the index budget.
pub(crate) fn index_over_budget(used: usize, budget: usize) -> String {
    format!(
        "(Pinned memories alone take {used} of the {budget} characters of the index budget: unpin some with `rustymem edit NAME --unpin` or raise it with `rustymem config set index-budget N`.)"
    )
}

/// What the session start hook prints when memory cannot be read.
pub(crate) fn memory_unavailable(detail: &str) -> String {
    format!(
        "rustymem memory: unavailable ({detail}). Pinned rules and the index were not loaded. Tell the user and run `rustymem doctor`.\n"
    )
}

/// Line added to the index when the daily backup failed.
pub(crate) fn backup_failed(detail: &str) -> String {
    format!(
        "rustymem daily backup failed: {detail}. Tell the user; `rustymem doctor` shows the backup folder.\n"
    )
}

/// Prompt for a secret typed at a terminal.
pub(crate) fn secret_prompt(name: &str) -> String {
    format!("Secret for {name} (typing is not shown): ")
}

/// Confirmation of a write.
pub(crate) fn saved(what: &str, name: &str) -> String {
    format!("{what}: {name}\n")
}

/// Counts of an import.
pub(crate) struct ImportCounts {
    pub added: u32,
    pub replaced: u32,
    pub kept: u32,
    pub skipped: usize,
}

/// Result of an import.
pub(crate) fn imported(counts: &ImportCounts, dry_run: bool) -> String {
    let prefix = if dry_run {
        "dry run, nothing written: "
    } else {
        ""
    };
    let mut text = format!(
        "{prefix}{} new, {} replaced, {} kept, {} skipped\n",
        counts.added, counts.replaced, counts.kept, counts.skipped
    );
    if counts.kept > 0 {
        text.push_str(KEPT_HINT);
    }
    text
}

/// One skipped import file.
pub(crate) fn skipped(file: &str, error: &DomainError) -> String {
    format!("skipped {file}: {}\n", domain_error(error))
}

/// Result of an export.
pub(crate) fn exported(files: u32, dir: &str) -> String {
    format!("exported {files} files to {dir}\n")
}

/// Result of a backup on request.
pub(crate) fn backed_up(file: &str) -> String {
    format!("backup written to {file}\n")
}

/// Prompt for the passphrase of a bundle; `again` asks for the confirmation.
pub(crate) const fn passphrase_prompt(again: bool) -> &'static str {
    if again {
        "Repeat the passphrase: "
    } else {
        "Passphrase for the bundle (12 to 1024 characters): "
    }
}

/// Result of a migration export.
pub(crate) fn migration_exported(done: &ExportedMigration, file: &str) -> String {
    format!(
        "migration bundle written to {file}: the database and {} secrets, {} bytes. Keep the passphrase: without it the file cannot be opened.\n",
        done.secrets, done.file_bytes
    )
}

/// Result of a migration import.
pub(crate) fn migration_imported(done: &ImportedMigration) -> String {
    let mut text = format!(
        "restored the database ({} bytes) and {} secrets\n",
        done.database_bytes, done.secrets
    );
    if let Some(copy) = &done.safety_copy {
        text.push_str("the previous database was copied to ");
        text.push_str(&copy.display().to_string());
        text.push('\n');
    }
    text
}

/// Installation report of `doctor`, before the index, backups and settings.
pub(crate) fn doctor(
    environment: &crate::commands::Environment,
    memories: u32,
    credentials: u32,
    topics: usize,
    keychain: &str,
) -> String {
    format!(
        "rustymem {}\ndatabase: {} (schema {})\n{memories} memories, {credentials} credentials, {topics} topics\n{keychain}\n",
        environment.version, environment.database, environment.schema
    )
}

/// Keychain line of `doctor`, with the sandbox hint when the round trip failed there.
pub(crate) fn keychain(probe: &KeychainProbe, sandbox: bool) -> String {
    match probe {
        KeychainProbe::Working => KEYCHAIN_OK.to_owned(),
        KeychainProbe::Failed { step, detail } => {
            let step = match step {
                ProbeStep::Store => "store",
                ProbeStep::Read => "read",
                ProbeStep::Delete => "delete",
                ProbeStep::Match => "match",
            };
            let hint = if sandbox {
                format!(" ({SANDBOX_HINT})")
            } else {
                String::new()
            };
            format!("keychain: failed to {step}: {detail}{hint}")
        }
    }
}

/// Signature line of `doctor`; nothing on systems without code signatures.
pub(crate) fn signature(signature: &BinarySignature) -> String {
    match signature {
        BinarySignature::Team(team) => format!(
            "\nsignature: team {team} (later builds of the same team read the secrets without prompts)"
        ),
        BinarySignature::AdHoc => "\nsignature: ad-hoc (a new build must move the secrets: scripts/rekey-keychain-macos.sh)".to_owned(),
        BinarySignature::Unknown => "\nsignature: unknown".to_owned(),
        BinarySignature::NotApplicable => String::new(),
    }
}

/// Size of the session index against its budget.
pub(crate) fn index_usage(used: usize, budget: usize) -> String {
    let percent = used.saturating_mul(100) / budget.max(1);
    format!("index: {used} of {budget} characters ({percent} %)\n")
}

/// Warning that the index is close to its budget.
pub(crate) fn index_near_budget() -> String {
    "warning: the index uses 90 % or more of its budget; raise it with `rustymem config set index-budget N` or archive memories with `rustymem rm NAME`\n".to_owned()
}

/// Warning that the newest daily backup is old or missing.
pub(crate) fn backup_stale(latest: Option<&str>) -> String {
    match latest {
        Some(latest) => format!(
            "warning: the newest daily backup is {latest}, more than two days old; check that the session start hook runs\n"
        ),
        None => "warning: daily backups are on but none exists yet\n".to_owned(),
    }
}

/// State of the daily backups in their folder.
pub(crate) fn backups(dir: &str, count: usize, latest: Option<&str>) -> String {
    match latest {
        Some(latest) => format!("daily backups: {count} in {dir}, latest {latest}\n"),
        None => format!("daily backups: none yet in {dir}\n"),
    }
}

/// Text for an error, without secret data.
pub(crate) fn error(error: &AppError) -> String {
    match error {
        AppError::Invalid(invalid) => domain_error(invalid),
        AppError::NotFound { entity, name } => {
            format!("{} not found: {name}", entity_name(*entity))
        }
        AppError::AlreadyExists { entity, name } => already_exists(*entity, name),
        AppError::SecretStore { detail } => format!("system keychain error: {detail}"),
        AppError::Storage { detail } => format!("database error: {detail}"),
        AppError::Files { detail } => format!("file error: {detail}"),
        AppError::Program { program, detail } => format!("cannot run {program}: {detail}"),
        AppError::Bundle(failure) => bundle_failure(*failure).to_owned(),
        AppError::NotApproved(refusal) => not_approved(*refusal).to_owned(),
    }
}

/// Text for a bundle that cannot be used.
const fn bundle_failure(failure: BundleFailure) -> &'static str {
    match failure {
        BundleFailure::NotABundle => "this file is not a rustymem migration bundle",
        BundleFailure::UnsupportedFormat => {
            "this bundle was made by a newer rustymem or uses settings this build does not accept; update rustymem"
        }
        BundleFailure::WrongPassphraseOrDamaged => {
            "wrong passphrase, or the bundle file is damaged"
        }
        BundleFailure::DatabaseImage => {
            "the database inside the bundle is damaged or not supported"
        }
    }
}

/// Text for an error; inside the Codex sandbox a missing secret or keychain error says why.
pub(crate) fn error_in(failure: &AppError, sandbox: bool) -> String {
    let text = error(failure);
    let keychain_related = matches!(
        failure,
        AppError::SecretStore { .. }
            | AppError::NotFound {
                entity: Entity::Secret,
                ..
            }
    );
    if sandbox && keychain_related {
        format!("{text} ({SANDBOX_HINT})")
    } else {
        text
    }
}

/// Exit code of an error.
pub(crate) fn exit_code(error: &AppError) -> u8 {
    match error {
        AppError::NotFound { .. } => 3,
        AppError::AlreadyExists { .. } => 4,
        AppError::Invalid(_) | AppError::Bundle(_) => 5,
        AppError::NotApproved(_) => 6,
        AppError::SecretStore { .. }
        | AppError::Storage { .. }
        | AppError::Files { .. }
        | AppError::Program { .. } => 1,
    }
}

/// Text for a broken rule.
pub(crate) fn domain_error(error: &DomainError) -> String {
    format!(
        "invalid {}: {}",
        field_name(error.field),
        reason(error.field, error.reason)
    )
}

/// What already exists, with the way out when there is one.
fn already_exists(entity: Entity, name: &str) -> String {
    match entity {
        Entity::Memory => format!("memory already exists: {name} (add --replace to overwrite)"),
        Entity::Folder => {
            format!("folder is not empty: {name} (export into a new or empty folder)")
        }
        Entity::File => format!("file already exists: {name} (choose a new file name)"),
        Entity::Database => "the database already holds memories or credentials (add --replace to keep a copy of it and replace it)".to_owned(),
        Entity::Topic | Entity::Credential | Entity::Secret => {
            format!("{} already exists: {name}", entity_name(entity))
        }
    }
}

/// Name of a record kind.
fn entity_name(entity: Entity) -> &'static str {
    match entity {
        Entity::Memory => "memory",
        Entity::Topic => "topic",
        Entity::Credential => "credential",
        Entity::Secret => "secret",
        Entity::Folder => "folder",
        Entity::File => "file",
        Entity::Database => "database",
    }
}

/// Name of a field.
fn field_name(field: Field) -> &'static str {
    match field {
        Field::MemoryName => "memory name",
        Field::TopicName => "topic name",
        Field::CredentialName => "credential name",
        Field::SessionId => "session id",
        Field::Description => "description",
        Field::Body => "body",
        Field::MemoryKind => "kind (user, feedback, project or reference)",
        Field::CredentialKind => "kind (ssh, http, database, api or other)",
        Field::Host => "host",
        Field::Port => "port",
        Field::Username => "user",
        Field::Secret => "secret",
        Field::SearchText => "search words",
        Field::ResultLimit => "limit",
        Field::UnusedDays => "days",
        Field::SettingKey => {
            "setting (autosave, autosave-threshold, autosave-limit, index-budget, backup-dir, backup-keep)"
        }
        Field::SettingValue => "setting value",
        Field::BackupFile => "backup file name",
        Field::EnvVarName => "environment variable name",
        Field::Program => "program",
        Field::Passphrase => "passphrase",
        Field::SecretAction => "secret log action",
        Field::SecretOutcome => "secret log outcome",
    }
}

/// Why a value was rejected.
fn reason(field: Field, reason: Reason) -> String {
    let is_name = matches!(
        field,
        Field::MemoryName | Field::TopicName | Field::CredentialName
    );
    let unit = if matches!(field, Field::Body | Field::Secret) {
        "bytes"
    } else {
        "characters"
    };
    match reason {
        Reason::Empty => "it is empty".to_owned(),
        Reason::TooLong { max } => format!("longer than {max} {unit}"),
        Reason::TooMany { max } => format!("more than {max} words"),
        Reason::BadCharacter if is_name => {
            "use lowercase letters, digits, '-', '_' and '.', starting with a letter or digit"
                .to_owned()
        }
        Reason::BadCharacter if field == Field::EnvVarName => {
            "use letters, digits and '_', not starting with a digit".to_owned()
        }
        Reason::BadCharacter => "it has a character that is not allowed".to_owned(),
        Reason::MultiLine => "it must be a single line".to_owned(),
        Reason::OutOfRange { min, max } => format!("it must be from {min} to {max}"),
        Reason::NotAbsolute => "it must be an absolute folder path, or off".to_owned(),
        Reason::Unknown => "unknown value".to_owned(),
        Reason::Mismatch => "the two entries differ".to_owned(),
    }
}
