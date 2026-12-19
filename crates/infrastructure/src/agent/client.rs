//! The sandboxed side: sends the arguments to the agent and prints what comes back.

use std::io::{BufReader, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

use rustymem_application::AppError;
use rustymem_domain::{AgentVerdict, agent_verdict};

use super::MAX_LINE;
use super::protocol::{Frame, Request, receive, send};

/// Runs a command through the agent at `socket` and returns its exit code. Standard input is
/// sent only for commands that read it.
pub fn forward_to_agent(socket: &Path, args: Vec<String>) -> Result<u8, AppError> {
    let failed = |error: std::io::Error| AppError::Program {
        program: format!("rustymem agent at {}", socket.display()),
        detail: error.to_string(),
    };
    let stdin = match agent_verdict(&args) {
        AgentVerdict::Run { stdin: true } => {
            let mut text = String::new();
            std::io::stdin()
                .take(MAX_LINE)
                .read_to_string(&mut text)
                .map_err(failed)?;
            Some(text)
        }
        _ => None,
    };
    let mut stream = UnixStream::connect(socket).map_err(failed)?;
    send(&mut stream, &Request { args, stdin }).map_err(failed)?;
    let mut reader = BufReader::new(stream);
    loop {
        match receive::<Frame>(&mut reader).map_err(failed)? {
            Some(Frame::Out(text)) => write(std::io::stdout(), &text),
            Some(Frame::Err(text)) => write(std::io::stderr(), &text),
            Some(Frame::Exit(code)) => return Ok(code),
            None => {
                return Err(failed(std::io::Error::from(
                    std::io::ErrorKind::UnexpectedEof,
                )));
            }
        }
    }
}

/// Prints agent output; a closed output loses only text.
fn write(mut to: impl Write, text: &str) {
    to.write_all(text.as_bytes()).ok();
    to.flush().ok();
}
