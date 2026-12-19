//! The `rustymem` binary: the only place that builds adapters and wires them to the command line.

mod agent;

use std::ffi::OsString;
use std::process::ExitCode;

use rustymem_application::AppError;
use rustymem_infrastructure::{
    ApprovalChannels, ApprovalWording, BackupFiles, BundleFiles, ChildPrograms, CodesignInspector,
    JsonlTranscripts, KeyringVault, MarkdownFiles, SealKeeper, SqliteStore, SystemApprover,
    SystemClock, default_database_path,
};
use rustymem_presentation::{
    APPROVAL_ALLOW, APPROVAL_DENY, APPROVAL_TERMINAL_HINT, APPROVAL_TITLE, APPROVAL_YES, Cli,
    Command, ConfigAction, CredAction, Environment, MigrateAction, NO_HOME, Services,
    approval_question, fail_startup, owner_reason, parse, run,
};

const KEYCHAIN_SERVICE: &str = "rustymem-db";
/// Set to `none` to refuse every approval without asking; tests use it. It can only make the
/// gate stricter.
const APPROVAL_VARIABLE: &str = "RUSTYMEM_APPROVAL";

// Parses the arguments, opens the database and runs the command.
fn main() -> ExitCode {
    let raw: Vec<OsString> = std::env::args_os().collect();
    #[cfg(unix)]
    if let Some(code) = rustymem_infrastructure::answer_askpass(&raw) {
        return code;
    }
    let cli = match parse(raw.clone()) {
        Ok(cli) => cli,
        Err(code) => return code,
    };
    if let Command::Agent { socket } = &cli.command {
        return agent::serve(&cli, socket.as_deref());
    }
    agent::forward(&cli, &raw).unwrap_or_else(|| run_here(&cli))
}

// Opens the database and the keychain and runs the command in this process.
fn run_here(cli: &Cli) -> ExitCode {
    let Some(path) = cli.db.clone().or_else(default_database_path) else {
        return fail_startup(
            cli,
            &AppError::Files {
                detail: NO_HOME.to_owned(),
            },
        );
    };
    let opened = SqliteStore::open(&path).and_then(|store| Ok((store.schema_version()?, store)));
    let (schema, store) = match opened {
        Ok(opened) => opened,
        Err(error) => return fail_startup(cli, &error),
    };
    let keeper = match SealKeeper::new(&store, &path) {
        Ok(keeper) => keeper,
        Err(error) => return fail_startup(cli, &error),
    };
    let vault = KeyringVault::new(KEYCHAIN_SERVICE);
    let transcripts = JsonlTranscripts::new();
    let approver = approver();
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
        ssh: &ChildPrograms,
        receiver: &ChildPrograms,
        signatures: &CodesignInspector,
        approver: &approver,
        secret_log: &keeper,
        integrity: &keeper,
        grants: &keeper,
        http: &ChildPrograms,
        scanner: &ChildPrograms,
    };
    let environment = environment(&path, schema);
    run_sealed(cli, &services, &environment, &keeper)
}

// Runs the command; one that changes sealed settings or credentials seals the result again
// when the state was intact before it.
fn run_sealed(
    cli: &Cli,
    services: &Services<'_>,
    environment: &Environment,
    keeper: &SealKeeper<'_>,
) -> ExitCode {
    let changes_seal = changes_sealed_state(&cli.command);
    if changes_seal {
        rustymem_application::IntegrityGuard::integrity(keeper).ok();
    }
    let code = run(cli, services, environment);
    if changes_seal {
        keeper.refresh().ok();
    }
    code
}

// Commands that may change sealed settings or credentials; secret uses seal as they log.
fn changes_sealed_state(command: &Command) -> bool {
    match command {
        Command::Cred { action } => matches!(
            action,
            CredAction::Add(_)
                | CredAction::Rm { .. }
                | CredAction::Bind { .. }
                | CredAction::Pin { .. }
        ),
        Command::Config { action } => matches!(action, Some(ConfigAction::Set { .. })),
        Command::Migrate { action } => matches!(action, MigrateAction::Import(_)),
        _ => false,
    }
}

// Facts about this installation, for `doctor` and error texts.
fn environment(path: &std::path::Path, schema: u32) -> Environment {
    Environment {
        database: path.display().to_string(),
        schema,
        version: env!("CARGO_PKG_VERSION"),
        codex_sandbox: std::env::var_os("CODEX_SANDBOX").is_some(),
        via_agent: agent::is_caller(),
    }
}

// The approver with the texts of the presentation layer.
fn approver() -> SystemApprover {
    let wording = ApprovalWording {
        title: APPROVAL_TITLE,
        allow: APPROVAL_ALLOW,
        deny: APPROVAL_DENY,
        question: approval_question,
        terminal_hint: APPROVAL_TERMINAL_HINT,
        terminal_yes: APPROVAL_YES,
        owner_reason,
    };
    SystemApprover::new(wording, approval_channels())
}

// Every way of asking, unless the environment turns them all off.
fn approval_channels() -> ApprovalChannels {
    match std::env::var(APPROVAL_VARIABLE) {
        Ok(value) if value == "none" => ApprovalChannels::None,
        _ => ApprovalChannels::DialogOrTerminal,
    }
}
