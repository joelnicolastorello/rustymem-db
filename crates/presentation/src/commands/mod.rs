//! Dispatch of commands to use cases; this layer only translates.

mod catalog;
mod guarded;
mod handover;
mod memories;
mod migrate;
mod transfer;

use std::io::{IsTerminal, Read, Write};
use std::process::ExitCode;

use rustymem_application::{
    AddressedEntries, AppError, ApprovalGrants, Approver, BackupFolder, Clock,
    CredentialRepository, CredentialSecrets, DatabaseBackup, HostKeyScanner, HttpClient,
    IntegrityGuard, ListInput, MemoryRepository, MemorySink, MemorySource, MigrationArchive,
    ProgramRunner, SearchIndex, SecretGate, SecretReceiver, SecretUseLog, SecretVault,
    SessionRepository, SettingsRepository, SignatureInspector, SshConnector, TopicRepository,
    TranscriptReader, UnitOfWork,
};
use rustymem_domain::{BackupOwner, DomainError, Field, Reason};

use crate::cli::{Cli, Command, CredAction, HookEvent};
use crate::mcp::McpPorts;
use crate::{hooks, messages};

const MAX_STDIN_BYTES: u64 = 1024 * 1024;
/// The largest request body `rustymem http` reads from standard input.
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;

/// Every port the commands use, built by the binary.
pub struct Services<'a> {
    pub memories: &'a dyn MemoryRepository,
    pub topics: &'a dyn TopicRepository,
    pub search: &'a dyn SearchIndex,
    pub credentials: &'a dyn CredentialRepository,
    /// The credentials' secrets, in versioned entries of this database's namespace.
    pub secrets: &'a dyn CredentialSecrets,
    /// Entries addressed directly, for the receiving side of `cred handover`.
    pub entries: &'a dyn AddressedEntries,
    /// A vault of its own for the `doctor` round trip, apart from the credentials' secrets.
    pub probe_secrets: &'a dyn SecretVault,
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
        SecretGate::new(self.settings, self.approver, self.secret_log, self.clock).guarded(
            self.integrity,
            self.grants,
            self.work,
        )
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
    /// The folder of this database's daily backups inside the backup folder.
    pub backup_owner: BackupOwner,
    /// This run is the receiving side of a handover from rustymem 0.8 (decision 0029).
    pub old_handover: bool,
}

/// Runs a command, prints its output and returns the exit code; hooks always exit with 0.
pub fn run(cli: &Cli, services: &Services<'_>, environment: &Environment) -> ExitCode {
    if let Command::Hook { event } = &cli.command {
        return hooks::run(*event, services, environment);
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
        Command::Cred { action } => handover::old_sender(services, action, environment)
            .unwrap_or_else(|| catalog::credentials(services, action, json, environment.via_agent)),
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

/// Reads at most 1 MiB of standard input; a terminal gives an empty text, and more than the
/// limit is refused instead of being cut.
pub(crate) fn piped_input() -> Result<String, AppError> {
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return Ok(String::new());
    }
    let bytes = read_limited(stdin.lock(), MAX_STDIN_BYTES, Field::Body)?;
    String::from_utf8(bytes).map_err(|_| AppError::Files {
        detail: "standard input is not UTF-8".to_owned(),
    })
}

/// Reads at most `limit` bytes; one byte more fails as too long for `field`.
pub(crate) fn read_limited(from: impl Read, limit: u64, field: Field) -> Result<Vec<u8>, AppError> {
    let mut bytes = Vec::new();
    from.take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| AppError::Files {
            detail: error.to_string(),
        })?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > limit {
        let max = usize::try_from(limit).unwrap_or(usize::MAX);
        return Err(DomainError::new(field, Reason::TooLong { max }).into());
    }
    Ok(bytes)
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

/// A text argument where `-` means standard input; `-` with nothing on standard input is an
/// error, so a missing input never empties a body or appends nothing as a success.
pub(crate) fn text_or_stdin(value: &str) -> Result<String, AppError> {
    if value != "-" {
        return Ok(value.to_owned());
    }
    let text = piped_input()?;
    if text.trim().is_empty() {
        return Err(DomainError::new(Field::Body, Reason::Empty).into());
    }
    Ok(text)
}

/// What a forwarded command reads from standard input.
#[derive(Debug, PartialEq, Eq)]
enum ForwardedInput<'c> {
    /// Nothing.
    Nothing,
    /// A new secret for this credential, without echo at a terminal.
    Secret(&'c str),
    /// Text of at most 1 MiB, as the command itself would read it.
    Text,
    /// A request body of at most 16 MiB, bytes as they are, as `rustymem http` reads it.
    Body,
}

/// What the parsed command reads from standard input.
fn forwarded_kind(cli: &Cli) -> ForwardedInput<'_> {
    let dash = |value: Option<&str>| value == Some("-");
    let text = match &cli.command {
        Command::Cred {
            action: CredAction::Add(args),
        } if args.secret_stdin => return ForwardedInput::Secret(&args.name),
        Command::Http {
            data_stdin: true, ..
        } => return ForwardedInput::Body,
        Command::Hook { .. }
        | Command::Cred {
            action: CredAction::Pin {
                keys_stdin: true, ..
            },
        } => true,
        Command::Add(args) => dash(args.body.as_deref()),
        Command::Edit(args) => dash(args.body.as_deref()),
        Command::Append { text, .. } => text == "-",
        _ => false,
    };
    if text {
        ForwardedInput::Text
    } else {
        ForwardedInput::Nothing
    }
}

/// What a command forwarded to `rustymem agent` reads from standard input, read here from the
/// parsed command with the same limits and format the command has when run directly: a new
/// secret without echo at a terminal, a body or paragraph given as `-`, host keys, a hook's
/// JSON, or a request body as bytes. `None` when the command reads nothing.
pub fn forwarded_input(cli: &Cli) -> Result<Option<Vec<u8>>, AppError> {
    match forwarded_kind(cli) {
        ForwardedInput::Nothing => Ok(None),
        ForwardedInput::Secret(name) => secret_input(name).map(|text| Some(text.into_bytes())),
        ForwardedInput::Text => piped_input().map(|text| Some(text.into_bytes())),
        ForwardedInput::Body => guarded::body().map(Some),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_forwarded_request_body_is_read_as_bytes_with_the_http_limit() {
        use clap::Parser;
        let http = Cli::try_parse_from(["rustymem", "http", "api", "/x", "--data-stdin"]).unwrap();
        assert_eq!(forwarded_kind(&http), ForwardedInput::Body);
        let append = Cli::try_parse_from(["rustymem", "append", "note", "-"]).unwrap();
        assert_eq!(forwarded_kind(&append), ForwardedInput::Text);
        let binary = [0xff_u8, 0, 0xfe];
        assert_eq!(
            read_limited(&binary[..], MAX_BODY_BYTES, Field::HttpRequest).unwrap(),
            binary
        );
    }

    #[test]
    fn input_over_the_limit_is_refused_instead_of_cut() {
        assert_eq!(
            read_limited(&b"12345"[..], 5, Field::Body).unwrap(),
            b"12345"
        );
        let over = read_limited(&b"123456"[..], 5, Field::HttpRequest);
        assert!(matches!(over, Err(AppError::Invalid(_))));
    }
}
