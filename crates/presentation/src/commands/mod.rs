//! Dispatch of commands to use cases; this layer only translates.

mod catalog;
mod guarded;
mod memories;
mod migrate;
mod transfer;

use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use rustymem_application::{
    AppError, ApprovalGrants, Approver, BackupFolder, Clock, CredentialRepository, DatabaseBackup,
    HostKeyScanner, HttpClient, IntegrityGuard, ListInput, MemoryRepository, MemorySink,
    MemorySource, MigrationArchive, ProgramRunner, SearchIndex, SecretGate, SecretReceiver,
    SecretUseLog, SecretVault, SessionRepository, SettingsRepository, SignatureInspector,
    SshConnector, TopicRepository, TranscriptReader, UnitOfWork,
};

use crate::cli::{Cli, Command, CredAction, HookEvent};
use crate::mcp::McpPorts;
use crate::{hooks, messages};

const MAX_STDIN_BYTES: u64 = 1024 * 1024;

/// Every port the commands use, built by the binary.
pub struct Services<'a> {
    pub memories: &'a dyn MemoryRepository,
    pub topics: &'a dyn TopicRepository,
    pub search: &'a dyn SearchIndex,
    pub credentials: &'a dyn CredentialRepository,
    pub secrets: &'a dyn SecretVault,
    pub settings: &'a dyn SettingsRepository,
    pub sessions: &'a dyn SessionRepository,
    pub transcripts: &'a dyn TranscriptReader,
    pub source: &'a dyn MemorySource,
    pub sink: &'a dyn MemorySink,
    pub database: &'a dyn DatabaseBackup,
    pub archive: &'a dyn MigrationArchive,
    pub backups: &'a dyn BackupFolder,
    pub work: &'a dyn UnitOfWork,
    pub clock: &'a dyn Clock,
    pub programs: &'a dyn ProgramRunner,
    pub ssh: &'a dyn SshConnector,
    pub receiver: &'a dyn SecretReceiver,
    pub signatures: &'a dyn SignatureInspector,
    pub approver: &'a dyn Approver,
    pub secret_log: &'a dyn SecretUseLog,
    pub integrity: &'a dyn IntegrityGuard,
    pub grants: &'a dyn ApprovalGrants,
    pub http: &'a dyn HttpClient,
    pub scanner: &'a dyn HostKeyScanner,
}

impl<'a> Services<'a> {
    /// The gate every secret passes through.
    pub(crate) fn gate(&self) -> SecretGate<'a> {
        SecretGate::new(self.settings, self.approver, self.secret_log, self.clock)
            .guarded(self.integrity, self.grants)
    }
}

/// Facts about the installation, for `doctor`.
pub struct Environment {
    pub database: String,
    pub schema: u32,
    pub version: &'static str,
    /// The Codex sandbox variable is set, so the keychain may be out of reach.
    pub codex_sandbox: bool,
    /// The command came from a sandboxed assistant through `rustymem agent`.
    pub via_agent: bool,
}

/// Runs a command, prints its output and returns the exit code; hooks always exit with 0.
pub fn run(cli: &Cli, services: &Services<'_>, environment: &Environment) -> ExitCode {
    if let Command::Hook { event } = &cli.command {
        return hooks::run(*event, services);
    }
    if let Command::Mcp = &cli.command {
        return crate::mcp::run(&McpPorts {
            memories: services.memories,
            topics: services.topics,
            search: services.search,
            settings: services.settings,
            work: services.work,
            clock: services.clock,
        });
    }
    if let Some(code) = run_program(cli, services, environment) {
        return code;
    }
    match execute(cli, services, environment) {
        Ok(text) => print(&text),
        Err(error) => fail(&error, environment),
    }
}

// Commands that run another program and exit with its code: `cred exec`, `ssh` and `http`.
fn run_program(cli: &Cli, services: &Services<'_>, environment: &Environment) -> Option<ExitCode> {
    if let Command::Cred {
        action:
            CredAction::Exec {
                name,
                env,
                stdin,
                command,
            },
    } = &cli.command
    {
        return Some(match catalog::exec(services, name, env, *stdin, command) {
            Ok(code) => ExitCode::from(code),
            Err(error) => fail(&error, environment),
        });
    }
    if let Command::Ssh { name, command } = &cli.command {
        return Some(
            match catalog::ssh(services, name, command, environment.via_agent) {
                Ok(code) => ExitCode::from(code),
                Err(error) => fail(&error, environment),
            },
        );
    }
    if let Command::Http {
        name,
        path,
        method,
        headers,
        auth,
        data_stdin,
    } = &cli.command
    {
        let args = guarded::HttpArgs {
            name,
            path,
            method,
            headers,
            auth,
            data_stdin: *data_stdin,
        };
        return Some(
            match guarded::http(services, &args, environment.via_agent) {
                Ok(code) => ExitCode::from(code),
                Err(error) => fail(&error, environment),
            },
        );
    }
    None
}

/// Reports a failed command and returns its exit code.
fn fail(error: &AppError, environment: &Environment) -> ExitCode {
    report(&messages::error_in(error, environment.codex_sandbox));
    ExitCode::from(messages::exit_code(error))
}

/// Reports a failure to open the database; hooks exit with 0, and the session start hook also
/// tells the assistant that memory is missing.
pub fn fail_startup(cli: &Cli, error: &AppError) -> ExitCode {
    let text = messages::error(error);
    report(&text);
    match cli.command {
        Command::Hook {
            event: HookEvent::SessionStart,
        } => print(&messages::memory_unavailable(&text)),
        Command::Hook { .. } => ExitCode::SUCCESS,
        _ => ExitCode::from(messages::exit_code(error)),
    }
}

// Sends each command to its handler.
fn execute(
    cli: &Cli,
    services: &Services<'_>,
    environment: &Environment,
) -> Result<String, AppError> {
    let json = cli.json;
    match &cli.command {
        Command::Index { here } => catalog::index(services, here.as_deref(), json),
        Command::Find {
            words,
            topic,
            limit,
        } => memories::find(services, words.join(" "), topic.clone(), *limit, json),
        Command::Show { names } => memories::show(services, names, json),
        Command::List {
            topic,
            pinned,
            archived,
            unused,
            days,
        } => {
            let input = ListInput {
                topic: topic.clone(),
                pinned: *pinned,
                archived: *archived,
                unused: *unused,
                days: *days,
            };
            memories::list(services, &input, json)
        }
        Command::Add(args) => memories::add(services, args),
        Command::Edit(args) => memories::edit(services, args),
        Command::Append { name, text } => memories::append(services, name, text),
        Command::Rm { name, purge } => memories::remove(services, name, *purge),
        Command::Restore { name } => memories::restore(services, name),
        Command::Topics { action } => catalog::topics(services, action.as_ref(), json),
        Command::Cred { action } => catalog::credentials(services, action, json),
        Command::Config { action } => catalog::config(services, action.as_ref(), json),
        Command::Import(args) => transfer::import(services, args),
        Command::Export { dir } => transfer::export(services, dir),
        Command::Backup { file } => transfer::backup(services, file),
        Command::Migrate { action } => migrate::run(services, environment, action),
        Command::Doctor => transfer::doctor(services, environment),
        Command::Hook { .. }
        | Command::Mcp
        | Command::Ssh { .. }
        | Command::Http { .. }
        | Command::Agent { .. } => Ok(String::new()),
    }
}

/// Writes and flushes standard output.
pub(crate) fn write_out(text: &str) -> std::io::Result<()> {
    let mut stdout = std::io::stdout().lock();
    stdout
        .write_all(text.as_bytes())
        .and_then(|()| stdout.flush())
}

/// Writes to standard output; a closed pipe is not an error.
pub(crate) fn print(text: &str) -> ExitCode {
    match write_out(text) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) if error.kind() == std::io::ErrorKind::BrokenPipe => ExitCode::SUCCESS,
        Err(_) => ExitCode::from(1),
    }
}

/// Writes one line to standard error; when it is closed there is nowhere else to tell.
pub(crate) fn report(text: &str) {
    let mut stderr = std::io::stderr().lock();
    writeln!(stderr, "rustymem: {text}").unwrap_or_default();
}

/// Reads at most 1 MiB of standard input; a terminal gives an empty text.
pub(crate) fn piped_input() -> Result<String, AppError> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(String::new());
    }
    let mut bytes = Vec::new();
    stdin
        .lock()
        .take(MAX_STDIN_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Files {
            detail: error.to_string(),
        })?;
    String::from_utf8(bytes).map_err(|_| AppError::Files {
        detail: "standard input is not UTF-8".to_owned(),
    })
}

/// A secret from standard input, or typed at a terminal without echo.
pub(crate) fn secret_input(name: &str) -> Result<String, AppError> {
    if !std::io::stdin().is_terminal() {
        return piped_input();
    }
    rpassword::prompt_password(messages::secret_prompt(name)).map_err(|error| AppError::Files {
        detail: error.to_string(),
    })
}

/// A text argument where `-` means standard input.
pub(crate) fn text_or_stdin(value: &str) -> Result<String, AppError> {
    if value == "-" {
        piped_input()
    } else {
        Ok(value.to_owned())
    }
}
