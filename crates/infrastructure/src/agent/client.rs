//! The sandboxed side: sends the arguments to the agent and prints what comes back.

use std::io::{BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::Path;

use rustymem_application::AppError;

use super::protocol::{Frame, MAX_FRAME, MAX_REQUEST, Request, decode, encode, receive, send};

/// Runs a command through the agent at `socket` and returns its exit code. `stdin` is what the
/// command reads from standard input, already read by the caller from the parsed command (a
/// secret without echo at a terminal); `None` gives the command no input at all. A request over
/// the agent's limit is refused before anything is sent, and output that cannot be written here
/// is an error, never a quiet success.
pub fn forward_to_agent(
    socket: &Path,
    args: Vec<String>,
    stdin: Option<&[u8]>,
) -> Result<u8, AppError> {
    let failed = |error: std::io::Error| AppError::Program {
        program: format!("rustymem agent at {}", socket.display()),
        detail: error.to_string(),
    };
    let request = Request {
        args,
        stdin: stdin.map(encode),
    };
    let mut stream = UnixStream::connect(socket).map_err(failed)?;
    send(&mut stream, &request, MAX_REQUEST).map_err(failed)?;
    let mut reader = BufReader::new(stream);
    loop {
        match receive::<Frame>(&mut reader, MAX_FRAME).map_err(failed)? {
            Some(Frame::Out(hex)) => write(std::io::stdout(), &hex).map_err(failed)?,
            Some(Frame::Err(hex)) => write(std::io::stderr(), &hex).map_err(failed)?,
            Some(Frame::Exit(code)) => return Ok(code),
            None => {
                return Err(failed(std::io::Error::from(
                    std::io::ErrorKind::UnexpectedEof,
                )));
            }
        }
    }
}

/// Prints one chunk of agent output as the bytes it was.
fn write(mut to: impl Write, hex: &str) -> std::io::Result<()> {
    to.write_all(&decode(hex)?)?;
    to.flush()
}
