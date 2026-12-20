//! `migrate export` and `migrate import`: the whole installation in one encrypted file.

use std::io::Read;
use std::path::{Path, PathBuf};

use rustymem_application::{
    AppError, ExportMigration, ImportMigration, MigrationExportPorts, MigrationImportInput,
    MigrationImportPorts,
};
use rustymem_domain::{DomainError, Field, Passphrase, Reason};
use zeroize::Zeroizing;

use super::{Environment, Services};
use crate::cli::{MigrateAction, MigrateExportArgs, MigrateImportArgs};
use crate::messages;

// Longest standard input accepted for a passphrase: 1024 characters of up to four bytes, a break.
const MAX_PASSPHRASE_INPUT: u64 = 4 * 1024 + 2;

/// `migrate`: sends each action to its handler.
pub(super) fn run(
    services: &Services<'_>,
    environment: &Environment,
    action: &MigrateAction,
) -> Result<String, AppError> {
    match action {
        MigrateAction::Export(args) => export(services, args),
        MigrateAction::Import(args) => import(services, environment, args),
    }
}

/// `migrate export`: asks for the passphrase (twice at a terminal) and writes the bundle.
fn export(services: &Services<'_>, args: &MigrateExportArgs) -> Result<String, AppError> {
    let passphrase = read_passphrase(args.passphrase_stdin, true)?;
    let gate = services.gate();
    let ports = MigrationExportPorts {
        credentials: services.credentials,
        secrets: services.secrets,
        database: services.database,
        archive: services.archive,
        work: services.work,
    };
    let done = ExportMigration::new(ports, &gate).execute(&args.file, &passphrase)?;
    Ok(messages::migration_exported(
        &done,
        &args.file.display().to_string(),
    ))
}

/// `migrate import`: restores the bundle, keeping a copy of the current database on `--replace`.
fn import(
    services: &Services<'_>,
    environment: &Environment,
    args: &MigrateImportArgs,
) -> Result<String, AppError> {
    let input = MigrationImportInput {
        file: args.file.clone(),
        passphrase: read_passphrase(args.passphrase_stdin, false)?,
        replace: args.replace,
        safety_copy: safety_copy_path(
            Path::new(&environment.database),
            services.clock.now().unix_seconds(),
        ),
    };
    let done = ImportMigration::new(MigrationImportPorts {
        archive: services.archive,
        database: services.database,
        memories: services.memories,
        topics: services.topics,
        credentials: services.credentials,
        settings: services.settings,
        secrets: services.secrets,
        work: services.work,
    })
    .execute(&input)?;
    Ok(messages::migration_imported(&done))
}

/// `<database folder>/memory-before-import-<unix seconds>.db`.
fn safety_copy_path(database: &Path, seconds: i64) -> PathBuf {
    let folder = database
        .parent()
        .filter(|folder| !folder.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    folder.join(format!("memory-before-import-{seconds}.db"))
}

/// The passphrase from standard input, or typed at the terminal without echo (twice to confirm
/// when `confirm` is set); it is never taken from an argument.
fn read_passphrase(from_stdin: bool, confirm: bool) -> Result<Passphrase, AppError> {
    if from_stdin {
        return Passphrase::new(&stdin_text()?).map_err(AppError::from);
    }
    let first = prompt(false)?;
    if confirm && first != prompt(true)? {
        return Err(DomainError::new(Field::Passphrase, Reason::Mismatch).into());
    }
    Passphrase::new(&first).map_err(AppError::from)
}

/// One hidden line typed at the terminal.
fn prompt(again: bool) -> Result<Zeroizing<String>, AppError> {
    rpassword::prompt_password(messages::passphrase_prompt(again))
        .map(Zeroizing::new)
        .map_err(|error| AppError::Files {
            detail: error.to_string(),
        })
}

/// All of standard input without its one trailing line break.
fn stdin_text() -> Result<Zeroizing<String>, AppError> {
    let mut bytes = Zeroizing::new(Vec::new());
    std::io::stdin()
        .lock()
        .take(MAX_PASSPHRASE_INPUT)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Files {
            detail: error.to_string(),
        })?;
    let text = std::str::from_utf8(&bytes).map_err(|_| AppError::Files {
        detail: "standard input is not UTF-8".to_owned(),
    })?;
    let text = text.strip_suffix('\n').unwrap_or(text);
    Ok(Zeroizing::new(
        text.strip_suffix('\r').unwrap_or(text).to_owned(),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_safety_copy_sits_next_to_the_database() {
        assert_eq!(
            safety_copy_path(Path::new("/data/memory.db"), 1_765_000_000),
            Path::new("/data/memory-before-import-1765000000.db")
        );
        assert_eq!(
            safety_copy_path(Path::new("memory.db"), 5),
            Path::new("./memory-before-import-5.db")
        );
    }
}
