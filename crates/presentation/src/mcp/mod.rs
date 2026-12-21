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

/// Why a session ended before its input did.
#[derive(Debug)]
enum Ended {
    /// The `mcp` setting was turned off, or cannot be read.
    Disabled(Option<AppError>),
    /// Reading a request or writing a reply failed.
    Failed(String),
}

/// Serves requests until standard input closes; refuses when the `mcp` setting is off, at the
/// start and before every request, so turning it off also ends the sessions already open.
pub(crate) fn run(ports: &McpPorts<'_>) -> ExitCode {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    match serve(ports, stdin.lock(), stdout.lock()) {
        Ok(()) => ExitCode::SUCCESS,
        Err(Ended::Disabled(None)) => {
            report(&text::disabled());
            ExitCode::from(text::REFUSED_EXIT)
        }
        Err(Ended::Disabled(Some(error))) => fail(&error),
        Err(Ended::Failed(detail)) => {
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

/// Whether the `mcp` setting still allows serving; a setting that cannot be read ends it too.
fn still_enabled(ports: &McpPorts<'_>) -> Result<(), Ended> {
    match ports.settings.load() {
        Ok(settings) if settings.mcp => Ok(()),
        Ok(_) => Err(Ended::Disabled(None)),
        Err(error) => Err(Ended::Disabled(Some(error))),
    }
}

/// Reads one JSON-RPC message per line and writes one line per reply, flushing each; the
/// setting is read again before each request.
fn serve(
    ports: &McpPorts<'_>,
    mut input: impl BufRead,
    mut output: impl Write,
) -> Result<(), Ended> {
    still_enabled(ports)?;
    loop {
        let Some(line) = read_line(&mut input).map_err(Ended::Failed)? else {
            return Ok(());
        };
        let reply = match line {
            Line::Text(line) if line.trim().is_empty() => continue,
            Line::Text(line) => {
                still_enabled(ports)?;
                protocol::handle_line(ports, &line)
            }
            Line::Invalid => {
                still_enabled(ports)?;
                Some(protocol::parse_failure())
            }
        };
        if let Some(reply) = reply {
            writeln!(output, "{reply}")
                .and_then(|()| output.flush())
                .map_err(|error| Ended::Failed(text::io_failure(&error.to_string())))?;
        }
    }
}

/// One request line as read from the input.
enum Line {
    Text(String),
    /// Bytes that are not UTF-8; never repaired, so nothing is parsed or stored from them.
    Invalid,
}

/// One line without its break; `None` at the end of input.
fn read_line(input: &mut impl BufRead) -> Result<Option<Line>, String> {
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
    Ok(Some(match String::from_utf8(bytes) {
        Ok(line) => Line::Text(line),
        Err(_) => Line::Invalid,
    }))
}
