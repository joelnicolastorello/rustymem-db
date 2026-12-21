//! Import, export, backup and diagnostics.

use std::path::{Path, PathBuf};

use rustymem_application::{
    AppError, BackupDatabase, ExportMemories, ImportInput, ImportMemories, IndexQueries,
    LONG_MEMORY_BYTES, MemoryQueries, ProbeKeychain, SecretNamespace, SettingsQuery, TopicQueries,
};
use rustymem_domain::{BackupDir, DailyBackupName, Settings, backups_are_stale};

use super::{Environment, Services};
use crate::cli::ImportArgs;
use crate::messages::{self, ImportCounts};
use crate::render;

/// `import`: Markdown memory files into the database.
pub(super) fn import(services: &Services<'_>, args: &ImportArgs) -> Result<String, AppError> {
    let input = ImportInput {
        dir: args.dir.clone(),
        map: args.map.clone(),
        default_topic: args.topic.clone(),
        replace: args.replace,
        dry_run: args.dry_run,
    };
    let report = ImportMemories::new(
        services.source,
        services.memories,
        services.topics,
        services.work,
        services.clock,
    )
    .execute(&input)?;
    let counts = ImportCounts {
        added: report.added,
        replaced: report.replaced,
        kept: report.kept,
        skipped: report.skipped.len(),
    };
    let mut text = messages::imported(&counts, args.dry_run);
    for skipped in &report.skipped {
        text.push_str(&messages::skipped(&skipped.file, &skipped.error));
    }
    Ok(text)
}

/// `export`: everything but secrets as Markdown.
pub(super) fn export(services: &Services<'_>, dir: &Path) -> Result<String, AppError> {
    let files = ExportMemories::new(
        services.memories,
        services.topics,
        services.credentials,
        services.sink,
        services.work,
    )
    .execute(dir)?;
    Ok(messages::exported(files, &dir.display().to_string()))
}

/// `backup`: a consistent copy of the database in a new file.
pub(super) fn backup(services: &Services<'_>, file: &Path) -> Result<String, AppError> {
    BackupDatabase::new(services.database).execute(file)?;
    Ok(messages::backed_up(&file.display().to_string()))
}

/// `doctor`: version, database, counts, keychain, index size, backups and settings.
pub(super) fn doctor(
    services: &Services<'_>,
    environment: &Environment,
) -> Result<String, AppError> {
    let topics =
        TopicQueries::new(services.topics, services.memories, services.credentials).list()?;
    let memories: u32 = topics.iter().map(|topic| topic.memories).sum();
    let credentials: u32 = topics.iter().map(|topic| topic.credentials).sum();
    let keychain = keychain_report(services, environment)?;
    let settings = SettingsQuery::new(services.settings).load()?;
    let index = IndexQueries::new(
        services.memories,
        services.topics,
        services.credentials,
        services.settings,
    )
    .session_index(None)?;
    let used = render::index(&index).chars().count();
    let budget = usize::try_from(index.budget.get()).unwrap_or(usize::MAX);
    let mut text = messages::doctor(environment, memories, credentials, topics.len(), &keychain);
    text.push_str(messages::seal_line(services.integrity.integrity()?));
    text.push_str(&messages::log_chain(services.integrity.log_chain()?));
    text.push_str(&messages::index_usage(used, budget));
    let (backups, backup_warning) = backups_report(services, environment, &settings);
    text.push_str(&backups);
    text.push_str(&render::settings(&settings));
    if index.budget.is_nearly_full(used) {
        text.push_str(&messages::index_near_budget());
    }
    let long = MemoryQueries::new(services.memories, services.clock).long()?;
    text.push_str(&messages::long_memories(&long, LONG_MEMORY_BYTES));
    text.push_str(&backup_warning);
    Ok(text)
}

/// The keychain line from a real round trip, the sandbox hint when it failed inside the Codex
/// sandbox, and the signature line of the running binary.
fn keychain_report(services: &Services<'_>, environment: &Environment) -> Result<String, AppError> {
    let probe = ProbeKeychain::new(services.probe_secrets, services.clock).execute()?;
    let mut text = messages::keychain(&probe, environment.codex_sandbox);
    let namespace = SecretNamespace::new(services.secrets).summary()?;
    text.push_str(&messages::vault::namespace_line(&namespace));
    text.push_str(&messages::signature(&services.signatures.inspect()));
    Ok(text)
}

/// The backups line (how many daily backups there are and which is the latest; a read error is
/// shown, not raised) and, when backups are on and the newest is old or missing, a warning.
fn backups_report(
    services: &Services<'_>,
    environment: &Environment,
    settings: &Settings,
) -> (String, String) {
    let BackupDir::Folder(folder) = &settings.backup.dir else {
        return (messages::BACKUPS_OFF.to_owned(), String::new());
    };
    let own = PathBuf::from(folder).join(environment.backup_owner.as_str());
    match services.backups.daily_backups(&own) {
        Ok(names) => {
            let latest = names.iter().max().map(DailyBackupName::as_str);
            let line = messages::backups(&own.display().to_string(), names.len(), latest);
            let warning = if backups_are_stale(&names, services.clock.now()) {
                messages::backup_stale(latest)
            } else {
                String::new()
            };
            (line, warning)
        }
        Err(error) => (format!("{}\n", messages::error(&error)), String::new()),
    }
}
