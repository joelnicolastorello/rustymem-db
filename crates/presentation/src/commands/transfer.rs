//! Import, export and diagnostics.

use std::path::Path;

use rustymem_application::{
    AppError, CredentialQueries, ExportMemories, ImportInput, ImportMemories, SettingsQuery,
    TopicQueries,
};

use super::{Environment, Services};
use crate::cli::ImportArgs;
use crate::{messages, render};

/// `import`: Markdown memory files into the database.
pub(super) fn import(services: &Services<'_>, args: &ImportArgs) -> Result<String, AppError> {
    let input = ImportInput {
        dir: args.dir.clone(),
        map: args.map.clone(),
        default_topic: args.topic.clone(),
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
    let mut text = messages::imported(
        report.added,
        report.replaced,
        report.skipped.len(),
        args.dry_run,
    );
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

/// `doctor`: version, database, counts, keychain and settings.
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
    Ok(
        messages::doctor(environment, memories, credentials, topics.len(), &keychain)
            + &render::settings(&settings),
    )
}
