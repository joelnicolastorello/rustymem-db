//! Import, export, backup and diagnostics.

use std::path::{Path, PathBuf};

use rustymem_application::{
    AppError, BackupDatabase, CredentialQueries, ExportMemories, ImportInput, ImportMemories,
    MemoryQueries, SettingsQuery, TopicQueries,
};
use rustymem_domain::{BackupDir, DailyBackupName, Settings};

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
    let keychain =
        match CredentialQueries::new(services.credentials, services.secrets).keychain_status() {
            Ok(()) => messages::KEYCHAIN_OK.to_owned(),
            Err(error) => messages::error(&error),
        };
    let settings = SettingsQuery::new(services.settings).load()?;
    let index = MemoryQueries::new(services.memories, services.topics, services.settings)
        .session_index()?;
    let used = render::index(&index).chars().count();
    let budget = usize::try_from(index.budget.get()).unwrap_or(usize::MAX);
    let mut text = messages::doctor(environment, memories, credentials, topics.len(), &keychain);
    text.push_str(&messages::index_usage(used, budget));
    text.push_str(&backups_line(services, &settings));
    text.push_str(&render::settings(&settings));
    Ok(text)
}

/// How many daily backups there are and which is the latest; a read error is shown, not raised.
fn backups_line(services: &Services<'_>, settings: &Settings) -> String {
    let BackupDir::Folder(folder) = &settings.backup.dir else {
        return messages::BACKUPS_OFF.to_owned();
    };
    match services.backups.daily_backups(&PathBuf::from(folder)) {
        Ok(names) => {
            let latest = names.iter().max().map(DailyBackupName::as_str);
            messages::backups(folder, names.len(), latest)
        }
        Err(error) => format!("{}\n", messages::error(&error)),
    }
}
