//! The child of one request: its own process group, and the watch for a client that went away.

use std::io::Read;
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process_group};

use super::{AGENT_VARIABLE, CALLER_AGENT, CALLER_VARIABLE, DATABASE_VARIABLE};

/// How often a running command is checked for a lost client.
const WATCH_EVERY: Duration = Duration::from_millis(50);

/// Starts the command as the agent's own child, in a process group of its own, with every
/// output piped.
pub(super) fn spawn(
    binary: &Path,
    database: &Path,
    args: &[String],
    reads_input: bool,
) -> std::io::Result<Child> {
    Command::new(binary)
        .args(args)
        .env_remove(AGENT_VARIABLE)
        .env(DATABASE_VARIABLE, database)
        .env(CALLER_VARIABLE, CALLER_AGENT)
        .process_group(0)
        .stdin(if reads_input {
            Stdio::piped()
        } else {
            Stdio::null()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
}

/// Watches the client's socket on a thread of its own and marks the client lost when it closes
/// or hangs up, whatever the command prints. The client sends nothing after its request, so
/// anything that arrives is ignored. The thread ends when the socket is shut down.
pub(super) fn watch_client(mut stream: UnixStream, lost: &Arc<AtomicBool>) -> JoinHandle<()> {
    let lost = Arc::clone(lost);
    std::thread::spawn(move || {
        let mut ignored = [0_u8; 64];
        loop {
            match stream.read(&mut ignored) {
                Ok(0) => break,
                Ok(_) => {}
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        lost.store(true, Ordering::SeqCst);
    })
}

/// Waits for the child; when the client is lost, stops the whole process group of the request
/// (the command and what it started), so a gone client never keeps a command or its slot.
pub(super) fn wait_unless_lost(
    child: &mut Child,
    lost: &AtomicBool,
) -> std::io::Result<ExitStatus> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(status);
        }
        if lost.load(Ordering::SeqCst) {
            kill_group(child);
            return child.wait();
        }
        std::thread::sleep(WATCH_EVERY);
    }
}

// Sends SIGKILL to the child's group; the child alone when its group cannot be signalled.
fn kill_group(child: &mut Child) {
    let group = i32::try_from(child.id()).ok().and_then(Pid::from_raw);
    if group.is_none_or(|group| kill_process_group(group, Signal::KILL).is_err()) {
        child.kill().ok();
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;
    use std::time::Instant;

    use super::*;

    #[test]
    fn a_closed_socket_marks_the_client_lost_without_any_output() {
        let (client, server) = UnixStream::pair().unwrap();
        let lost = Arc::new(AtomicBool::new(false));
        let watcher = watch_client(server, &lost);
        assert!(!lost.load(Ordering::SeqCst));
        drop(client);
        watcher.join().unwrap();
        assert!(lost.load(Ordering::SeqCst));
    }

    #[test]
    fn bytes_from_a_client_that_stays_are_ignored_until_the_socket_is_shut_down() {
        let (mut client, server) = UnixStream::pair().unwrap();
        let lost = Arc::new(AtomicBool::new(false));
        let end = server.try_clone().unwrap();
        let watcher = watch_client(server, &lost);
        client.write_all(b"stray bytes").unwrap();
        std::thread::sleep(Duration::from_millis(100));
        assert!(!lost.load(Ordering::SeqCst));
        end.shutdown(std::net::Shutdown::Both).unwrap();
        watcher.join().unwrap();
    }

    #[test]
    fn a_lost_client_stops_a_silent_command_and_what_it_started() {
        let (client, server) = UnixStream::pair().unwrap();
        let lost = Arc::new(AtomicBool::new(false));
        let watcher = watch_client(server, &lost);
        let mut command = Command::new("/bin/sh");
        command
            .args(["-c", "sleep 30 & wait"])
            .process_group(0)
            .stdout(Stdio::piped());
        let mut child = command.spawn().unwrap();
        let mut output = child.stdout.take().unwrap();
        // The pipe reaches its end only when every process that holds it is gone.
        let ended = std::thread::spawn(move || output.read_to_end(&mut Vec::new()).is_ok());
        let started = Instant::now();
        drop(client);
        let status = wait_unless_lost(&mut child, &lost).unwrap();
        assert!(!status.success());
        assert!(ended.join().unwrap());
        assert!(started.elapsed() < Duration::from_secs(5));
        watcher.join().unwrap();
    }
}
