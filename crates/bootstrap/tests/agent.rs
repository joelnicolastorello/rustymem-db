//! `rustymem agent`: a sandboxed assistant's commands forwarded over the socket (decision 0023).
#![cfg(unix)]
#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

use std::io::Write;
use std::path::PathBuf;
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

const BINARY: &str = env!("CARGO_BIN_EXE_rustymem");

/// A database and an agent serving it; the agent stops when this is dropped.
struct Agent {
    dir: tempfile::TempDir,
    child: Child,
}

impl Agent {
    // The database is named with `--db`, never through the environment, as a person starts it.
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("a.sock");
        let child = Command::new(BINARY)
            .args(["agent", "--socket"])
            .arg(&socket)
            .arg("--db")
            .arg(dir.path().join("memory.db"))
            .env("RUSTYMEM_DB", dir.path().join("default.db"))
            .env("RUSTYMEM_APPROVAL", "none")
            .env_remove("RUSTYMEM_AGENT")
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        let started = Instant::now();
        while !socket.exists() {
            assert!(started.elapsed() < Duration::from_secs(10), "no socket");
            std::thread::sleep(Duration::from_millis(20));
        }
        Self { dir, child }
    }

    fn socket(&self) -> PathBuf {
        self.dir.path().join("a.sock")
    }

    /// Runs `rustymem` as a sandboxed assistant would: no database of its own, only the socket.
    fn run(&self, args: &[&str], stdin: Option<&str>) -> Output {
        let mut child = Command::new(BINARY)
            .args(args)
            .env("RUSTYMEM_AGENT", self.socket())
            .env("RUSTYMEM_DB", self.dir.path().join("elsewhere.db"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(stdin.unwrap_or("").as_bytes()).unwrap();
        drop(input);
        child.wait_with_output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let output = self.run(args, None);
        assert!(output.status.success(), "{args:?}: {output:?}");
        String::from_utf8(output.stdout).unwrap()
    }
}

impl Drop for Agent {
    fn drop(&mut self) {
        self.child.kill().ok();
        self.child.wait().ok();
    }
}

#[test]
fn memory_commands_reach_the_agents_database() {
    let agent = Agent::start();
    agent.ok(&[
        "add",
        "wsus",
        "-t",
        "work",
        "-d",
        "WSUS server",
        "--body",
        "on .246",
    ]);
    assert!(agent.ok(&["find", "wsus"]).contains("WSUS server"));
    assert!(agent.ok(&["show", "wsus"]).contains("on .246"));
    // The forwarded commands used the agent's own database: not the caller's, not a default one.
    assert!(agent.dir.path().join("memory.db").exists());
    assert!(!agent.dir.path().join("elsewhere.db").exists());
    assert!(!agent.dir.path().join("default.db").exists());
    assert_eq!(agent.run(&["show", "missing"], None).status.code(), Some(3));
}

#[test]
fn programs_files_and_other_databases_are_refused() {
    let agent = Agent::start();
    agent.ok(&["cred", "add", "box", "-k", "ssh", "--host", "10.0.0.5"]);
    for args in [
        ["cred", "exec", "box", "--", "/usr/bin/true"].as_slice(),
        &["cred", "rm", "box"],
        &["backup", "/tmp/copy.db"],
        &["--db", "/tmp/other.db", "list"],
        &["config", "set", "reveal-confirm", "off"],
    ] {
        let refused = agent.run(args, None);
        assert_eq!(refused.status.code(), Some(6), "{args:?}");
        assert!(String::from_utf8_lossy(&refused.stderr).contains("not run"));
    }
    assert!(agent.ok(&["cred", "list"]).contains("box"));
}

#[test]
fn ssh_through_the_agent_takes_only_bound_credentials() {
    let agent = Agent::start();
    agent.ok(&["cred", "add", "box", "-k", "ssh", "--host", "10.0.0.5"]);
    let open = agent.run(&["ssh", "box", "--", "uptime"], None);
    assert_eq!(open.status.code(), Some(6));
    assert!(String::from_utf8_lossy(&open.stderr).contains("bound"));
    agent.ok(&["cred", "bind", "box", "on"]);
    // Bound but without a secret: it gets as far as the keychain lookup.
    assert_eq!(
        agent
            .run(&["ssh", "box", "--", "uptime"], None)
            .status
            .code(),
        Some(3)
    );
}

#[test]
fn hooks_get_their_standard_input() {
    let agent = Agent::start();
    let output = agent.run(&["hook", "stop"], Some("{\"session_id\":\"s1\"}"));
    assert!(output.status.success(), "{output:?}");
    let added = agent.run(
        &["add", "note", "-t", "work", "-d", "x", "--body", "-"],
        Some("piped body"),
    );
    assert!(added.status.success(), "{added:?}");
    assert!(agent.ok(&["show", "note"]).contains("piped body"));
}
