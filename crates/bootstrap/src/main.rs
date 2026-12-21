//! The `rustymem` binary: the only place that builds adapters and wires them to the command line.

mod agent;

use std::ffi::OsString;
#[cfg(debug_assertions)]
use std::path::PathBuf;
use std::process::ExitCode;

use rustymem_application::{AppError, CredentialSecrets, SecretVault};
use rustymem_infrastructure::{
    ApprovalChannels, ApprovalWording, BackupFiles, BundleFiles, ChildPrograms, CodesignInspector,
    EntryStore, JsonlTranscripts, KeyringVault, MarkdownFiles, ReceivingEntries, SEAL_SERVICE,
    SHARED_SERVICE, SealKeeper, SqliteStore, SystemApprover, SystemClock, VersionedVault,
    default_database_path, is_old_handover_scratch,
};
use rustymem_presentation::{
    APPROVAL_ALLOW, APPROVAL_DENY, APPROVAL_TERMINAL_HINT, APPROVAL_TITLE, APPROVAL_YES,
    BackupOwner, Cli, Command, Environment, NO_HOME, Services, TEST_VAULT_UNSUPPORTED,
    TEST_VAULT_WITH_AGENT, approval_question, fail_startup, owner_reason, parse, run,
};

/// The keychain service of the `doctor` round trip; it never holds a credential's secret.
const PROBE_SERVICE: &str = "rustymem-db-doctor";
/// A folder that stands in for the keychain, so tests never reach it; only development builds
/// use it, and a release build given it refuses to start.
const TEST_VAULT_VARIABLE: &str = "RUSTYMEM_TEST_VAULT";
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
    let keeping = match keeping(
        std::env::var_os(TEST_VAULT_VARIABLE),
        cfg!(debug_assertions),
        agent::is_forwarding(),
    ) {
        Ok(keeping) => keeping,
        Err(error) => return fail_startup(&cli, &error),
    };
    if let Command::Agent { socket } = &cli.command {
        return agent::serve(&cli, socket.as_deref());
    }
    agent::forward(&cli, &raw).unwrap_or_else(|| run_here(&cli, &keeping))
}

/// Where this run keeps secrets: the system keychain, or a folder that stands in for it.
#[derive(Debug, PartialEq, Eq)]
enum Keeping {
    System,
    #[cfg(debug_assertions)]
    Folder(PathBuf),
}

// Chooses the secret store once, before anything opens; a test keychain that this build cannot
// use, or that an agent would ignore, stops the run instead of reaching the real one.
fn keeping(
    test_vault: Option<OsString>,
    test_build: bool,
    forwarding: bool,
) -> Result<Keeping, AppError> {
    let Some(dir) = test_vault.filter(|dir| !dir.is_empty()) else {
        return Ok(Keeping::System);
    };
    if !test_build {
        return Err(startup(TEST_VAULT_UNSUPPORTED));
    }
    if forwarding {
        return Err(startup(TEST_VAULT_WITH_AGENT));
    }
    folder(dir)
}

// The folder store; a release build has none and refuses.
#[cfg(debug_assertions)]
#[allow(clippy::unnecessary_wraps, reason = "the release twin fails")]
fn folder(dir: OsString) -> Result<Keeping, AppError> {
    Ok(Keeping::Folder(dir.into()))
}

// The folder store; a release build has none and refuses.
#[cfg(not(debug_assertions))]
fn folder(_: OsString) -> Result<Keeping, AppError> {
    Err(startup(TEST_VAULT_UNSUPPORTED))
}

// A startup failure about the environment.
fn startup(detail: &str) -> AppError {
    AppError::Files {
        detail: detail.to_owned(),
    }
}

// Opens the database and the keychain and runs the command in this process. Credentials,
// settings and restores go through the seal keeper, which seals each change as it is written.
fn run_here(cli: &Cli, keeping: &Keeping) -> ExitCode {
    let Some(path) = cli.db.clone().or_else(default_database_path) else {
        return fail_startup(
            cli,
            &AppError::Files {
                detail: NO_HOME.to_owned(),
            },
        );
    };
    let existed = path.exists();
    let opened = SqliteStore::open(&path).and_then(|store| Ok((store.schema_version()?, store)));
    let (schema, store) = match opened {
        Ok(opened) => opened,
        Err(error) => return fail_startup(cli, &error),
    };
    let keeper = match SealKeeper::new(&store, &path, vault(keeping, SEAL_SERVICE)) {
        Ok(keeper) => keeper,
        Err(error) => return fail_startup(cli, &error),
    };
    let maker = |service: &str| entries(keeping, service);
    let opened = VersionedVault::open(
        &store,
        &path,
        &maker,
        entries(keeping, SHARED_SERVICE),
        &SystemClock,
    );
    let secrets = match opened {
        Ok(secrets) => secrets,
        Err(error) => return fail_startup(cli, &error),
    };
    // Old entries left by a cut go now; a locked keychain only leaves them for the next run.
    secrets.settle().ok();
    let receiving = ReceivingEntries::new(&maker, entries(keeping, SHARED_SERVICE));
    let stores = Stores {
        store: &store,
        keeper: &keeper,
        secrets: &secrets,
        receiving: &receiving,
    };
    let mut environment = environment(&path, schema);
    environment.old_handover = is_old_handover_scratch(&path, existed) && !agent::is_caller();
    run_with(cli, &stores, keeping, &environment)
}

/// What an open database gives the commands.
struct Stores<'s> {
    store: &'s SqliteStore,
    keeper: &'s SealKeeper<'s>,
    secrets: &'s VersionedVault<'s>,
    receiving: &'s ReceivingEntries<'s>,
}

// Builds the other adapters around the open database and runs the command.
fn run_with(
    cli: &Cli,
    stores: &Stores<'_>,
    keeping: &Keeping,
    environment: &Environment,
) -> ExitCode {
    let (store, keeper) = (stores.store, stores.keeper);
    let probe = vault(keeping, PROBE_SERVICE);
    let transcripts = if agent::is_caller() {
        JsonlTranscripts::in_assistant_folders()
    } else {
        JsonlTranscripts::new()
    };
    let approver = approver();
    let services = Services {
        memories: store,
        topics: store,
        search: store,
        credentials: keeper,
        secrets: stores.secrets,
        entries: stores.receiving,
        probe_secrets: probe.as_ref(),
        settings: keeper,
        sessions: store,
        transcripts: &transcripts,
        source: &MarkdownFiles,
        sink: &MarkdownFiles,
        database: keeper,
        archive: &BundleFiles,
        backups: &BackupFiles,
        work: store,
        clock: &SystemClock,
        programs: &ChildPrograms,
        ssh: &ChildPrograms,
        receiver: &ChildPrograms,
        signatures: &CodesignInspector,
        approver: &approver,
        secret_log: keeper,
        integrity: keeper,
        grants: keeper,
        http: &ChildPrograms,
        scanner: &ChildPrograms,
    };
    run(cli, &services, environment)
}

// The entries of one service in the chosen store; the folder exists only in development builds.
fn vault(keeping: &Keeping, service: &str) -> Box<dyn SecretVault> {
    match keeping {
        #[cfg(debug_assertions)]
        Keeping::Folder(dir) => Box::new(rustymem_infrastructure::FolderVault::new(
            dir.clone(),
            service,
        )),
        Keeping::System => Box::new(KeyringVault::new(service)),
    }
}

// The entries of one service by account, in the chosen store.
fn entries(keeping: &Keeping, service: &str) -> Box<dyn EntryStore> {
    match keeping {
        #[cfg(debug_assertions)]
        Keeping::Folder(dir) => Box::new(rustymem_infrastructure::FolderVault::new(
            dir.clone(),
            service,
        )),
        Keeping::System => Box::new(KeyringVault::new(service)),
    }
}

// Facts about this installation, for `doctor` and error texts.
fn environment(path: &std::path::Path, schema: u32) -> Environment {
    let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    Environment {
        backup_owner: BackupOwner::of_database(&full.to_string_lossy()),
        database: path.display().to_string(),
        schema,
        version: env!("CARGO_PKG_VERSION"),
        codex_sandbox: std::env::var_os("CODEX_SANDBOX").is_some(),
        via_agent: agent::is_caller(),
        old_handover: false,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn without_the_variable_the_system_keychain_is_used() {
        assert_eq!(keeping(None, true, true).ok(), Some(Keeping::System));
        assert_eq!(
            keeping(Some(OsString::new()), false, false).ok(),
            Some(Keeping::System)
        );
    }

    #[test]
    fn a_release_build_given_a_test_keychain_refuses_to_start() {
        let refused = keeping(Some("/tmp/vault".into()), false, false);
        assert!(
            matches!(refused, Err(AppError::Files { detail }) if detail == TEST_VAULT_UNSUPPORTED)
        );
    }

    #[test]
    fn a_test_keychain_with_an_agent_socket_refuses_to_forward() {
        let refused = keeping(Some("/tmp/vault".into()), true, true);
        assert!(
            matches!(refused, Err(AppError::Files { detail }) if detail == TEST_VAULT_WITH_AGENT)
        );
    }

    #[cfg(debug_assertions)]
    #[test]
    fn a_development_build_uses_the_folder() {
        assert_eq!(
            keeping(Some("/tmp/vault".into()), true, false).ok(),
            Some(Keeping::Folder("/tmp/vault".into()))
        );
    }
}
