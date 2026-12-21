//! The agent: accepts connections and runs each allowed command as a child of its own binary.

use std::io::{BufReader, Read, Write};
use std::net::Shutdown;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use rustymem_application::AppError;
use rustymem_domain::{AgentVerdict, agent_verdict};

use super::folder::prepare_socket_folder;
use super::protocol::{
    CHUNK, Frame, MAX_FRAME, MAX_REQUEST, Request, decode, encode, receive, send,
};
use super::watch::{spawn, wait_unless_lost, watch_client};
use crate::programs::exit_code;

/// Exit code sent for a refused command: the one of a secret not handed out.
const REFUSED: u8 = 6;
/// Exit code sent for a request that is not one.
const MALFORMED: u8 = 2;
/// Exit code sent when output could not be relayed whole: the command's own code would say
/// it all went well.
const RELAY_FAILED: u8 = 1;
/// Connections served at once; more are refused until one ends.
const MAX_CONNECTIONS: usize = 16;
/// How long a connection may take to send its whole request.
const REQUEST_TIME: Duration = Duration::from_secs(30);
/// How long one message to the client may wait for it to read; a client that stops reading
/// loses its connection and its command is stopped.
const SEND_TIME: Duration = Duration::from_secs(30);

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
            prepare_socket_folder(folder)?;
        }
        self.clear_stale_socket()?;
        let listener = UnixListener::bind(&self.socket).map_err(failed)?;
        std::fs::set_permissions(&self.socket, std::fs::Permissions::from_mode(0o600))
            .map_err(failed)?;
        let open = Arc::new(AtomicUsize::new(0));
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            if open.fetch_add(1, Ordering::SeqCst) >= MAX_CONNECTIONS {
                open.fetch_sub(1, Ordering::SeqCst);
                send(&mut stream, &Frame::Exit(REFUSED), MAX_FRAME).ok();
                continue;
            }
            let binary = self.binary.clone();
            let database = self.database.clone();
            let refused = self.refused;
            let counted = Arc::clone(&open);
            // A connection that fails only loses its own answer.
            std::thread::spawn(move || {
                handle(stream, &binary, &database, refused).ok();
                counted.fetch_sub(1, Ordering::SeqCst);
            });
        }
        Ok(())
    }
}

impl AgentServer {
    // Removes only a socket no agent answers on: a regular file, a link, a running agent or a
    // socket that cannot be checked is left alone and refused. Two agents starting together:
    // the second `bind` fails on the path the first one made.
    fn clear_stale_socket(&self) -> Result<(), AppError> {
        use std::os::unix::fs::FileTypeExt;
        let taken = || AppError::AlreadyExists {
            entity: rustymem_application::Entity::File,
            name: self.socket.display().to_string(),
        };
        let metadata = match std::fs::symlink_metadata(&self.socket) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(_) => return Err(taken()),
        };
        if !metadata.file_type().is_socket() {
            return Err(taken());
        }
        match UnixStream::connect(&self.socket) {
            Err(error) if error.kind() == std::io::ErrorKind::ConnectionRefused => {
                std::fs::remove_file(&self.socket).map_err(|error| AppError::Files {
                    detail: format!("{}: {error}", self.socket.display()),
                })
            }
            _ => Err(taken()),
        }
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
    writer.set_write_timeout(Some(SEND_TIME))?;
    let mut reader = BufReader::new(Deadline::new(stream, REQUEST_TIME));
    let Ok(Some(request)) = receive::<Request>(&mut reader, MAX_REQUEST) else {
        return send(&mut writer, &Frame::Exit(MALFORMED), MAX_FRAME);
    };
    let Ok(input) = request.stdin.as_deref().map(decode).transpose() else {
        return send(&mut writer, &Frame::Exit(MALFORMED), MAX_FRAME);
    };
    if agent_verdict(&request.args) == AgentVerdict::Refuse {
        send(
            &mut writer,
            &Frame::Err(encode(refused.as_bytes())),
            MAX_FRAME,
        )?;
        return send(&mut writer, &Frame::Exit(REFUSED), MAX_FRAME);
    }
    // The request is whole: from here the socket is only watched for the client leaving.
    writer.set_read_timeout(None)?;
    let child = spawn(binary, database, &request.args, input.is_some())?;
    let lost = Arc::new(AtomicBool::new(false));
    let watcher = watch_client(writer.try_clone()?, &lost);
    let outcome = run_command(&writer, child, input, &lost);
    writer.shutdown(Shutdown::Both).ok();
    watcher.join().ok();
    outcome
}

/// Runs the command with its output streamed to the client, in its own process group that is
/// stopped when the client is lost.
fn run_command(
    writer: &UnixStream,
    mut child: Child,
    input: Option<Vec<u8>>,
    lost: &Arc<AtomicBool>,
) -> std::io::Result<()> {
    // The input is written from its own thread, so a child that writes much before it reads
    // never blocks against us.
    let feeder = match (child.stdin.take(), input) {
        (Some(mut pipe), Some(bytes)) => Some(std::thread::spawn(move || pipe.write_all(&bytes))),
        _ => None,
    };
    let shared = Arc::new(Mutex::new(writer.try_clone()?));
    let out = child
        .stdout
        .take()
        .map(|pipe| relay(pipe, &shared, lost, Frame::Out));
    let err = child
        .stderr
        .take()
        .map(|pipe| relay(pipe, &shared, lost, Frame::Err));
    let status = wait_unless_lost(&mut child, lost)?;
    let fed = feeder.is_none_or(|feeder| feeder.join().is_ok_and(|written| written.is_ok()));
    let relayed = [out, err]
        .into_iter()
        .flatten()
        .all(|copier| copier.join().is_ok_and(|copied| copied.is_ok()));
    let code = if fed && relayed {
        exit_code(status)
    } else {
        RELAY_FAILED
    };
    let mut writer = shared.lock().map_err(|_| std::io::Error::other("lock"))?;
    send(&mut *writer, &Frame::Exit(code), MAX_FRAME)
}

/// Sends a child's output in chunks of bytes, unchanged; a read or send that fails is returned,
/// so the exit code can say the output is not whole, and a failed send marks the client lost.
fn relay(
    mut pipe: impl Read + Send + 'static,
    writer: &Arc<Mutex<UnixStream>>,
    lost: &Arc<AtomicBool>,
    frame: fn(String) -> Frame,
) -> JoinHandle<std::io::Result<()>> {
    let writer = Arc::clone(writer);
    let lost = Arc::clone(lost);
    std::thread::spawn(move || {
        let mut chunk = vec![0; CHUNK];
        loop {
            let read = pipe.read(&mut chunk)?;
            if read == 0 {
                return Ok(());
            }
            let mut out = writer.lock().map_err(|_| std::io::Error::other("lock"))?;
            if let Err(error) = send(&mut *out, &frame(encode(&chunk[..read])), MAX_FRAME) {
                lost.store(true, Ordering::SeqCst);
                return Err(error);
            }
        }
    })
}

/// A stream whose reads all end by one moment, however slowly the other side sends.
struct Deadline {
    stream: UnixStream,
    until: Instant,
}

impl Deadline {
    /// Reads from `stream` for at most `time` in all.
    fn new(stream: UnixStream, time: Duration) -> Self {
        Self {
            stream,
            until: Instant::now() + time,
        }
    }
}

impl Read for Deadline {
    // Each read waits only for what is left of the total time.
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let left = self.until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(std::io::ErrorKind::TimedOut.into());
        }
        self.stream.set_read_timeout(Some(left))?;
        self.stream.read(buffer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn server(socket: &Path) -> AgentServer {
        AgentServer::new(socket.to_owned(), "/bin/false".into(), "x.db".into(), "no")
    }

    #[test]
    fn a_request_sent_slowly_ends_at_the_total_deadline() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let dripping = std::thread::spawn(move || {
            for _ in 0..40 {
                if client.write_all(b" ").is_err() {
                    return;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
        });
        let started = Instant::now();
        let mut reader = BufReader::new(Deadline::new(server, Duration::from_millis(200)));
        let read = receive::<Request>(&mut reader, MAX_REQUEST);
        assert!(read.is_err());
        assert!(started.elapsed() < Duration::from_millis(600));
        drop(reader);
        dripping.join().unwrap();
    }

    #[test]
    fn a_client_that_leaves_while_a_silent_command_runs_ends_it_and_what_it_started() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let script = dir.path().join("silent");
        let marker = dir.path().join("started");
        let body = format!(
            "#!/bin/sh\nsleep 30 &\ntouch '{}'\nwait\n",
            marker.display()
        );
        std::fs::write(&script, body).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let (mut client, connection) = UnixStream::pair().unwrap();
        let database = dir.path().join("x.db");
        let (done, ended) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            handle(connection, &script, &database, "no").ok();
            done.send(()).ok();
        });
        let request = Request {
            args: vec!["index".to_owned()],
            stdin: None,
        };
        send(&mut client, &request, MAX_REQUEST).unwrap();
        let waiting = Instant::now();
        while !marker.exists() && waiting.elapsed() < Duration::from_secs(10) {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(marker.exists(), "the command never started");
        let left = Instant::now();
        drop(client);
        // `handle` returns only after the command and every process that holds its output are
        // gone, which frees the connection slot.
        assert!(ended.recv_timeout(Duration::from_secs(5)).is_ok());
        assert!(left.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_regular_file_or_a_link_at_the_socket_path_is_never_removed() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("notes.txt");
        std::fs::write(&file, "keep me").unwrap();
        let refused = server(&file).clear_stale_socket();
        assert!(matches!(refused, Err(AppError::AlreadyExists { .. })));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "keep me");
        let link = dir.path().join("agent.sock");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        assert!(server(&link).clear_stale_socket().is_err());
        assert!(std::fs::symlink_metadata(&link).is_ok());
    }

    #[test]
    fn a_socket_left_by_a_stopped_agent_is_replaced_and_a_live_one_is_not() {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("agent.sock");
        let live = UnixListener::bind(&socket).unwrap();
        assert!(server(&socket).clear_stale_socket().is_err());
        drop(live);
        // A child forked by another test may hold the closed listener for a moment.
        let cleared = (0..50).any(|_| {
            let done = server(&socket).clear_stale_socket().is_ok();
            if !done {
                std::thread::sleep(std::time::Duration::from_millis(20));
            }
            done
        });
        assert!(cleared);
        assert!(!socket.exists());
    }
}
