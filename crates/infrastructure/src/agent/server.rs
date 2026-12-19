//! The agent: accepts connections and runs each allowed command as a child of its own binary.

use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use rustymem_application::AppError;
use rustymem_domain::{AgentVerdict, agent_verdict};

use super::protocol::{Frame, Request, receive, send};
use super::{AGENT_VARIABLE, CALLER_AGENT, CALLER_VARIABLE, DATABASE_VARIABLE};
use crate::programs::exit_code;

/// Exit code sent for a refused command: the one of a secret not handed out.
const REFUSED: u8 = 6;
/// Exit code sent for a request that is not one.
const MALFORMED: u8 = 2;

/// Serves one socket with one binary and one database; `refused` is the text sent for a
/// refused command.
pub struct AgentServer {
    socket: PathBuf,
    binary: PathBuf,
    database: PathBuf,
    refused: &'static str,
}

impl AgentServer {
    /// Prepares the server; nothing is opened yet.
    #[must_use]
    pub fn new(socket: PathBuf, binary: PathBuf, database: PathBuf, refused: &'static str) -> Self {
        Self {
            socket,
            binary,
            database,
            refused,
        }
    }

    /// Listens until the process ends. A socket file left by an agent that stopped is replaced;
    /// a running agent is not.
    pub fn serve(&self) -> Result<(), AppError> {
        let failed = |error: std::io::Error| AppError::Files {
            detail: format!("{}: {error}", self.socket.display()),
        };
        if let Some(folder) = self.socket.parent() {
            std::fs::create_dir_all(folder).map_err(failed)?;
        }
        if self.socket.exists() {
            if UnixStream::connect(&self.socket).is_ok() {
                return Err(AppError::AlreadyExists {
                    entity: rustymem_application::Entity::File,
                    name: self.socket.display().to_string(),
                });
            }
            std::fs::remove_file(&self.socket).map_err(failed)?;
        }
        let listener = UnixListener::bind(&self.socket).map_err(failed)?;
        std::fs::set_permissions(&self.socket, std::fs::Permissions::from_mode(0o600))
            .map_err(failed)?;
        for stream in listener.incoming() {
            let Ok(stream) = stream else { continue };
            let binary = self.binary.clone();
            let database = self.database.clone();
            let refused = self.refused;
            // A connection that fails only loses its own answer.
            std::thread::spawn(move || handle(stream, &binary, &database, refused).ok());
        }
        Ok(())
    }
}

/// Answers one request: refused, or run with its output streamed back.
fn handle(
    stream: UnixStream,
    binary: &Path,
    database: &Path,
    refused: &str,
) -> std::io::Result<()> {
    let mut writer = stream.try_clone()?;
    let mut reader = BufReader::new(stream);
    let Ok(Some(request)) = receive::<Request>(&mut reader) else {
        return send(&mut writer, &Frame::Exit(MALFORMED));
    };
    let AgentVerdict::Run { stdin } = agent_verdict(&request.args) else {
        send(&mut writer, &Frame::Err(refused.to_owned()))?;
        return send(&mut writer, &Frame::Exit(REFUSED));
    };
    let mut child = Command::new(binary)
        .args(&request.args)
        .env_remove(AGENT_VARIABLE)
        .env(DATABASE_VARIABLE, database)
        .env(CALLER_VARIABLE, CALLER_AGENT)
        .stdin(if stdin { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let (Some(mut input), Some(text)) = (child.stdin.take(), request.stdin) {
        input.write_all(text.as_bytes())?;
    }
    let shared = Arc::new(Mutex::new(writer));
    let out = child
        .stdout
        .take()
        .map(|pipe| relay(pipe, &shared, Frame::Out));
    let err = child
        .stderr
        .take()
        .map(|pipe| relay(pipe, &shared, Frame::Err));
    let status = child.wait()?;
    for copier in [out, err].into_iter().flatten() {
        copier.join().ok();
    }
    let mut writer = shared.lock().map_err(|_| std::io::Error::other("lock"))?;
    send(&mut *writer, &Frame::Exit(exit_code(status)))
}

/// Sends a child's output line by line, so no character is split.
fn relay(
    pipe: impl Read + Send + 'static,
    writer: &Arc<Mutex<UnixStream>>,
    frame: fn(String) -> Frame,
) -> JoinHandle<()> {
    let writer = Arc::clone(writer);
    std::thread::spawn(move || {
        let mut lines = BufReader::new(pipe);
        let mut line = Vec::new();
        while lines
            .read_until(b'\n', &mut line)
            .is_ok_and(|read| read > 0)
        {
            let text = String::from_utf8_lossy(&line).into_owned();
            let Ok(mut out) = writer.lock() else { return };
            if send(&mut *out, &frame(text)).is_err() {
                return;
            }
            line.clear();
        }
    })
}
