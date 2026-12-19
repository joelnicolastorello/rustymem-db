//! One JSON line per message: the request, then output lines and the exit code.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};

use super::MAX_LINE;

/// What the assistant's `rustymem` asks for.
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct Request {
    pub args: Vec<String>,
    pub stdin: Option<String>,
}

/// What the agent sends back: output lines in order, then the exit code.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Frame {
    Out(String),
    Err(String),
    Exit(u8),
}

/// Writes one message as a JSON line.
pub(super) fn send(to: &mut impl Write, message: &impl Serialize) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(message).map_err(std::io::Error::other)?;
    line.push(b'\n');
    to.write_all(&line)?;
    to.flush()
}

/// Reads one JSON line of at most `MAX_LINE` bytes; `None` at the end of the stream.
pub(super) fn receive<T: for<'de> Deserialize<'de>>(
    from: &mut (impl BufRead + ?Sized),
) -> std::io::Result<Option<T>> {
    let mut line = Vec::new();
    let mut limited = std::io::Read::take(from, MAX_LINE);
    let read = limited.read_until(b'\n', &mut line)?;
    if read == 0 {
        return Ok(None);
    }
    serde_json::from_slice(&line)
        .map(Some)
        .map_err(std::io::Error::other)
}
