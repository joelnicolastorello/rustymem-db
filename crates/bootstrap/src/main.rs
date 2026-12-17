//! The `rustymem` binary: the only place that builds adapters and wires them to the command line.

use std::process::ExitCode;

use rustymem_application::AppError;
use rustymem_infrastructure::{
    BackupFiles, BundleFiles, ChildPrograms, CodesignInspector, JsonlTranscripts, KeyringVault,
    MarkdownFiles, SqliteStore, SystemClock, default_database_path,
};
use rustymem_presentation::{Environment, NO_HOME, Services, fail_startup, parse, run};

const KEYCHAIN_SERVICE: &str = "rustymem-db";

// Parses the arguments, opens the database and runs the command.
fn main() -> ExitCode {
    let cli = match parse(std::env::args_os()) {
        Ok(cli) => cli,
        Err(code) => return code,
    };
    let Some(path) = cli.db.clone().or_else(default_database_path) else {
        return fail_startup(
            &cli,
            &AppError::Files {
                detail: NO_HOME.to_owned(),
            },
        );
    };
    let opened = SqliteStore::open(&path).and_then(|store| Ok((store.schema_version()?, store)));
    let (schema, store) = match opened {
        Ok(opened) => opened,
        Err(error) => return fail_startup(&cli, &error),
    };
    let vault = KeyringVault::new(KEYCHAIN_SERVICE);
    let transcripts = JsonlTranscripts::new();
    let services = Services {
        memories: &store,
        topics: &store,
        search: &store,
        credentials: &store,
        secrets: &vault,
        settings: &store,
        sessions: &store,
        transcripts: &transcripts,
        source: &MarkdownFiles,
        sink: &MarkdownFiles,
        database: &store,
        archive: &BundleFiles,
        backups: &BackupFiles,
        work: &store,
        clock: &SystemClock,
        programs: &ChildPrograms,
        signatures: &CodesignInspector,
    };
    let environment = Environment {
        database: path.display().to_string(),
        schema,
        version: env!("CARGO_PKG_VERSION"),
        codex_sandbox: std::env::var_os("CODEX_SANDBOX").is_some(),
    };
    run(&cli, &services, &environment)
}
