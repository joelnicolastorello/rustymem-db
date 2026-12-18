//! MCP server over standard input and output: memories only, never credentials.

mod protocol;
mod resources;
mod tools;

#[cfg(test)]
mod tests;

use std::io::{BufRead, Read, Write};
use std::process::ExitCode;

use rustymem_application::{
    AppError, Clock, MemoryRepository, SearchIndex, SettingsRepository, TopicRepository, UnitOfWork,
};

use crate::commands::report;
use crate::messages::{self, mcp as text};

/// Longest request line the server reads.
const MAX_LINE_BYTES: usize = 4 * 1024 * 1024;

/// The only ports the MCP server gets: no credentials, secrets, programs or approvals.
pub(crate) struct McpPorts<'a> {
    pub memories: &'a dyn MemoryRepository,
    pub topics: &'a dyn TopicRepository,
    pub search: &'a dyn SearchIndex,
    pub settings: &'a dyn SettingsRepository,
    pub work: &'a dyn UnitOfWork,
    pub clock: &'a dyn Clock,
}

/// Serves requests until standard input closes; refuses when the `mcp` setting is off.
pub(crate) fn run(ports: &McpPorts<'_>) -> ExitCode {
    match ports.settings.load() {
        Ok(settings) if settings.mcp => {}
        Ok(_) => {
            report(&text::disabled());
            return ExitCode::from(text::REFUSED_EXIT);
        }
        Err(error) => return fail(&error),
    }
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    match serve(ports, stdin.lock(), stdout.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(detail) => {
            report(&detail);
            ExitCode::from(1)
        }
    }
}

// Reports a failed start and returns its exit code.
fn fail(error: &AppError) -> ExitCode {
    report(&messages::error(error));
    ExitCode::from(messages::exit_code(error))
}

/// Reads one JSON-RPC message per line and writes one line per reply, flushing each.
fn serve(
    ports: &McpPorts<'_>,
    mut input: impl BufRead,
    mut output: impl Write,
) -> Result<(), String> {
    loop {
        let Some(line) = read_line(&mut input)? else {
            return Ok(());
        };
        if line.trim().is_empty() {
            continue;
        }
        if let Some(reply) = protocol::handle_line(ports, &line) {
            writeln!(output, "{reply}")
                .and_then(|()| output.flush())
                .map_err(|error| text::io_failure(&error.to_string()))?;
        }
    }
}

/// One line without its break; `None` at the end of input.
fn read_line(input: &mut impl BufRead) -> Result<Option<String>, String> {
    let mut bytes = Vec::new();
    let limit = u64::try_from(MAX_LINE_BYTES + 1).unwrap_or(u64::MAX);
    input
        .take(limit)
        .read_until(b'\n', &mut bytes)
        .map_err(|error| text::io_failure(&error.to_string()))?;
    if bytes.is_empty() {
        return Ok(None);
    }
    if bytes.len() > MAX_LINE_BYTES {
        return Err(text::line_too_long(MAX_LINE_BYTES));
    }
    Ok(Some(String::from_utf8_lossy(&bytes).into_owned()))
}
