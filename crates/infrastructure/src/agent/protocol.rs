//! One JSON line per message: the request, then output chunks and the exit code. Bytes travel
//! as hexadecimal, so output that is not text (an HTTP download) arrives unchanged.

use std::io::{BufRead, Write};

use serde::{Deserialize, Serialize};

/// Largest request: the arguments and up to 16 MiB of standard input, as hexadecimal.
pub(super) const MAX_REQUEST: u64 = 34 * 1024 * 1024;
/// Largest output message; output is sent in chunks well under it.
pub(super) const MAX_FRAME: u64 = 1024 * 1024;
/// Bytes of output per message.
pub(super) const CHUNK: usize = 32 * 1024;

/// What the assistant's `rustymem` asks for. No `Debug`: `stdin` may hold a new secret.
#[derive(Serialize, Deserialize)]
pub(super) struct Request {
    pub args: Vec<String>,
    /// Standard input as hexadecimal; `None` gives the command no input at all.
    pub stdin: Option<String>,
}

/// What the agent sends back: output chunks (hexadecimal) in order, then the exit code.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(super) enum Frame {
    Out(String),
    Err(String),
    Exit(u8),
}

/// One message as a JSON line, refused when it would be longer than `limit`.
pub(super) fn line(message: &impl Serialize, limit: u64) -> std::io::Result<Vec<u8>> {
    let mut line = serde_json::to_vec(message).map_err(std::io::Error::other)?;
    line.push(b'\n');
    if u64::try_from(line.len()).unwrap_or(u64::MAX) > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            format!("the message is over the {limit}-byte limit of rustymem agent"),
        ));
    }
    Ok(line)
}

/// Writes one message as a JSON line of at most `limit` bytes.
pub(super) fn send(
    to: &mut impl Write,
    message: &impl Serialize,
    limit: u64,
) -> std::io::Result<()> {
    to.write_all(&line(message, limit)?)?;
    to.flush()
}

/// Reads one JSON line of at most `limit` bytes; `None` at the end of the stream, and a line
/// cut by the limit is an error, not a message.
pub(super) fn receive<T: for<'de> Deserialize<'de>>(
    from: &mut (impl BufRead + ?Sized),
    limit: u64,
) -> std::io::Result<Option<T>> {
    let mut line = Vec::new();
    let mut limited = std::io::Read::take(from, limit);
    let read = limited.read_until(b'\n', &mut line)?;
    if read == 0 {
        return Ok(None);
    }
    if line.last() != Some(&b'\n') {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "a message of rustymem agent was cut or too long",
        ));
    }
    serde_json::from_slice(&line)
        .map(Some)
        .map_err(std::io::Error::other)
}

/// Bytes as lowercase hexadecimal.
pub(super) fn encode(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut text = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        text.push(char::from(DIGITS[usize::from(byte >> 4)]));
        text.push(char::from(DIGITS[usize::from(byte & 0x0f)]));
    }
    text
}

/// The bytes of a hexadecimal text; anything else is an error.
pub(super) fn decode(text: &str) -> std::io::Result<Vec<u8>> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "not hexadecimal");
    if !text.len().is_multiple_of(2) {
        return Err(bad());
    }
    (0..text.len())
        .step_by(2)
        .map(|start| {
            text.get(start..start + 2)
                .and_then(|pair| u8::from_str_radix(pair, 16).ok())
                .ok_or_else(bad)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn any_bytes_survive_the_trip() {
        let bytes: Vec<u8> = (0..=255).collect();
        assert_eq!(decode(&encode(&bytes)).unwrap(), bytes);
        assert!(decode("0g").is_err());
        assert!(decode("abc").is_err());
    }

    #[test]
    fn a_line_over_the_limit_is_refused_on_both_sides() {
        let frame = Frame::Out(encode(&[7; 100]));
        assert!(line(&frame, 50).is_err());
        let sent = line(&frame, 1000).unwrap();
        let mut cut = &sent[..];
        assert!(receive::<Frame>(&mut cut, 50).is_err());
        let mut whole = &sent[..];
        assert!(receive::<Frame>(&mut whole, 1000).unwrap().is_some());
    }
}
