//! `rustymem agent` and the forwarding of a sandboxed assistant's commands to it (decision 0023).

use std::ffi::OsString;
use std::path::Path;
use std::process::ExitCode;

use rustymem_application::AppError;
use rustymem_presentation::Cli;

#[cfg(unix)]
use rustymem_infrastructure::{
    AGENT_VARIABLE, AgentServer, CALLER_AGENT, CALLER_VARIABLE, default_agent_socket,
    default_database_path, forward_to_agent,
};
#[cfg(unix)]
use rustymem_presentation::{
    AGENT_NOT_UTF8, AGENT_REFUSED, NO_HOME, fail_startup, forwarded_input,
};

/// Serves the agent socket until the process ends.
#[cfg(unix)]
pub fn serve(cli: &Cli, socket: Option<&Path>) -> ExitCode {
    let Some(socket) = socket.map(Path::to_path_buf).or_else(default_agent_socket) else {
        return fail_startup(cli, &files(NO_HOME));
    };
    let Some(database) = cli.db.clone().or_else(default_database_path) else {
        return fail_startup(cli, &files(NO_HOME));
    };
    let binary = match std::env::current_exe() {
        Ok(binary) => binary,
        Err(error) => return fail_startup(cli, &files(&error.to_string())),
    };
    match AgentServer::new(socket, binary, database, AGENT_REFUSED).serve() {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => fail_startup(cli, &error),
    }
}

/// With `RUSTYMEM_AGENT` set, runs the command through the agent and returns its exit code;
/// `None` runs it here as usual.
#[cfg(unix)]
pub fn forward(cli: &Cli, raw: &[OsString]) -> Option<ExitCode> {
    let socket = std::env::var_os(AGENT_VARIABLE).filter(|value| !value.is_empty())?;
    let args: Option<Vec<String>> = raw
        .iter()
        .skip(1)
        .map(|word| word.to_str().map(str::to_owned))
        .collect();
    let Some(args) = args else {
        return Some(fail_startup(cli, &files(AGENT_NOT_UTF8)));
    };
    let stdin = match forwarded_input(cli) {
        Ok(stdin) => stdin,
        Err(error) => return Some(fail_startup(cli, &error)),
    };
    Some(
        match forward_to_agent(
            Path::new(&socket),
            args,
            stdin.as_deref().map(str::as_bytes),
        ) {
            Ok(code) => ExitCode::from(code),
            Err(error) => fail_startup(cli, &error),
        },
    )
}

/// Whether `RUSTYMEM_AGENT` asks this process to forward its command.
#[cfg(unix)]
pub fn is_forwarding() -> bool {
    std::env::var_os(AGENT_VARIABLE).is_some_and(|value| !value.is_empty())
}

/// Whether the agent started this process for a sandboxed assistant.
#[cfg(unix)]
pub fn is_caller() -> bool {
    std::env::var_os(CALLER_VARIABLE).is_some_and(|value| value == CALLER_AGENT)
}

/// The agent needs Unix sockets; Windows has none in the standard library.
#[cfg(not(unix))]
pub fn serve(cli: &Cli, _: Option<&Path>) -> ExitCode {
    rustymem_presentation::fail_startup(cli, &files(rustymem_presentation::AGENT_UNIX_ONLY))
}

/// No agent on Windows: every command runs here.
#[cfg(not(unix))]
pub fn forward(_: &Cli, _: &[OsString]) -> Option<ExitCode> {
    None
}

/// No agent on Windows: nothing is forwarded.
#[cfg(not(unix))]
pub fn is_forwarding() -> bool {
    false
}

/// No agent on Windows.
#[cfg(not(unix))]
pub fn is_caller() -> bool {
    false
}

/// A startup failure about files or the environment.
fn files(detail: &str) -> AppError {
    AppError::Files {
        detail: detail.to_owned(),
    }
}
