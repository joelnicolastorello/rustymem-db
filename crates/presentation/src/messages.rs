//! Every text the user or the assistant reads, in one place.

use rustymem_application::{AppError, Entity};
use rustymem_domain::{DomainError, Field, Reason};

/// Exit codes, shown after the help.
pub(crate) const EXIT_CODES: &str =
    "Exit codes: 0 ok, 1 failure, 2 usage, 3 not found, 4 already exists, 5 invalid value.";

pub(crate) const INDEX_PINNED: &str = "Pinned:";
pub(crate) const INDEX_TOPICS: &str = "Topics:";
pub(crate) const INDEX_FOOTER: &str = "Use: rustymem find <words> | show <name>... | topics show <topic> | cred show <name> [--reveal]. Save with skill rustymem-db:save (add/append).";
pub(crate) const NO_MATCHES: &str = "No matches. Try other words or `rustymem topics`.";
pub(crate) const NOTHING_LISTED: &str = "Nothing to list.";
pub(crate) const SECRET_STORED: &str = "in keychain (--reveal prints it)";
pub(crate) const SECRET_ABSENT: &str = "none";
pub(crate) const KEYCHAIN_OK: &str = "keychain: ok";
/// No home folder to hold the default database.
pub const NO_HOME: &str = "no home folder found; pass --db FILE or set RUSTYMEM_DB";

/// Text that the stop hook gives the assistant when it is time to save.
pub(crate) const AUTOSAVE_REMINDER: &str = "rustymem autosave: you have worked a while without saving memory. Before stopping, save what is durable and not stored yet: decisions, user preferences, project state, where things live, new credentials (`rustymem cred add`). One short fact per memory with `rustymem add`, or `rustymem append` to extend one; follow skill rustymem-db:save. Skip what code, git or docs already record. If nothing qualifies, stop without comment.";

/// First line of the session index.
pub(crate) fn index_header(memories: u32, topics: usize) -> String {
    format!(
        "rustymem memory: {memories} memories in {topics} topics. Look things up here before asking the user."
    )
}

/// Line that tells how many index lines did not fit.
pub(crate) fn index_more(hidden: usize) -> String {
    format!("(+{hidden} more lines: rustymem list --pinned / rustymem topics)")
}

/// Confirmation of a write.
pub(crate) fn saved(what: &str, name: &str) -> String {
    format!("{what}: {name}\n")
}

/// Result of an import.
pub(crate) fn imported(added: u32, replaced: u32, skipped: usize, dry_run: bool) -> String {
    let prefix = if dry_run {
        "dry run, nothing written: "
    } else {
        ""
    };
    format!("{prefix}{added} new, {replaced} replaced, {skipped} skipped\n")
}

/// One skipped import file.
pub(crate) fn skipped(file: &str, error: &DomainError) -> String {
    format!("skipped {file}: {}\n", domain_error(error))
}

/// Result of an export.
pub(crate) fn exported(files: u32, dir: &str) -> String {
    format!("exported {files} files to {dir}\n")
}

/// Installation report of `doctor`, before the settings.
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

/// Text for an error, without secret data.
pub(crate) fn error(error: &AppError) -> String {
    match error {
        AppError::Invalid(invalid) => domain_error(invalid),
        AppError::NotFound { entity, name } => {
            format!("{} not found: {name}", entity_name(*entity))
        }
        AppError::AlreadyExists { entity, name } => {
            format!(
                "{} already exists: {name} (add --replace to overwrite)",
                entity_name(*entity)
            )
        }
        AppError::SecretStore { detail } => format!("system keychain error: {detail}"),
        AppError::Storage { detail } => format!("database error: {detail}"),
        AppError::Files { detail } => format!("file error: {detail}"),
    }
}

/// Exit code of an error.
pub(crate) fn exit_code(error: &AppError) -> u8 {
    match error {
        AppError::NotFound { .. } => 3,
        AppError::AlreadyExists { .. } => 4,
        AppError::Invalid(_) => 5,
        AppError::SecretStore { .. } | AppError::Storage { .. } | AppError::Files { .. } => 1,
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

/// Name of a record kind.
fn entity_name(entity: Entity) -> &'static str {
    match entity {
        Entity::Memory => "memory",
        Entity::Topic => "topic",
        Entity::Credential => "credential",
        Entity::Secret => "secret",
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
        Field::SettingKey => "setting (autosave, autosave-threshold, autosave-limit, index-budget)",
        Field::SettingValue => "setting value",
    }
}

/// Why a value was rejected.
fn reason(field: Field, reason: Reason) -> String {
    let is_name = matches!(
        field,
        Field::MemoryName | Field::TopicName | Field::CredentialName
    );
    match reason {
        Reason::Empty => "it is empty".to_owned(),
        Reason::TooLong { max } => format!("longer than {max}"),
        Reason::BadCharacter if is_name => {
            "use lowercase letters, digits, '-', '_' and '.', starting with a letter or digit"
                .to_owned()
        }
        Reason::BadCharacter => "it has a character that is not allowed".to_owned(),
        Reason::MultiLine => "it must be a single line".to_owned(),
        Reason::OutOfRange { min, max } => format!("it must be from {min} to {max}"),
        Reason::Unknown => "unknown value".to_owned(),
    }
}
