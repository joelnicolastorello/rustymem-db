//! End-to-end checks of the 0.8 rules: strict mode, the approval window, pinned host keys,
//! `rustymem http` and the seal (decision 0025). Approvals are always refused without asking.

#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

mod common;

use std::io::Write;
use std::process::{Output, Stdio};

/// A throwaway database.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn run(&self, args: &[&str], stdin: &str) -> Output {
        let mut child = common::rustymem()
            .args(args)
            .env("RUSTYMEM_DB", self.dir.path().join("memory.db"))
            .env("RUSTYMEM_TEST_VAULT", self.dir.path().join("vault"))
            .env("RUSTYMEM_APPROVAL", "none")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input.write_all(stdin.as_bytes()).unwrap();
        drop(input);
        child.wait_with_output().unwrap()
    }

    fn ok(&self, args: &[&str], stdin: &str) -> String {
        let output = self.run(args, stdin);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?} failed: {error}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn code(&self, args: &[&str]) -> i32 {
        self.run(args, "").status.code().unwrap()
    }

    fn error(&self, args: &[&str]) -> String {
        String::from_utf8(self.run(args, "").stderr).unwrap()
    }

    fn sql(&self, statement: &str) {
        rusqlite::Connection::open(self.dir.path().join("memory.db"))
            .unwrap()
            .execute_batch(statement)
            .unwrap();
    }

    /// A credential marked as having a secret, without touching the real keychain: every test
    /// here is refused before a secret would be read.
    fn stored(&self, name: &str, host: &str) {
        self.ok(&["cred", "add", name, "--host", host], "");
        self.sql(&format!(
            "UPDATE credentials SET has_secret = 1 WHERE name = '{name}'"
        ));
    }
}

#[test]
fn strict_mode_turns_on_freely_and_off_only_with_the_owner() {
    let sandbox = Sandbox::new();
    sandbox.stored("box", "10.0.0.5");
    sandbox.sql("INSERT INTO settings (key, value) VALUES ('reveal-confirm', 'off')");
    sandbox.ok(&["config", "set", "exec", "off"], "");
    let exec = ["cred", "exec", "box", "--env", "X", "--", "/usr/bin/true"];
    assert_eq!(sandbox.code(&exec), 6);
    assert!(sandbox.error(&exec).contains("strict mode"));
    assert_eq!(sandbox.code(&["config", "set", "exec", "on"]), 6);
    assert_eq!(sandbox.ok(&["config", "get", "exec"], ""), "off\n");
}

#[test]
fn a_longer_approval_window_needs_the_owner_and_a_shorter_one_does_not() {
    let sandbox = Sandbox::new();
    assert_eq!(sandbox.ok(&["config", "get", "approval-window"], ""), "0\n");
    assert_eq!(sandbox.code(&["config", "set", "approval-window", "30"]), 6);
    assert_ne!(
        sandbox.code(&["config", "set", "approval-window", "999"]),
        0
    );
    sandbox.sql("INSERT INTO settings (key, value) VALUES ('approval-window', '30')");
    sandbox.ok(&["config", "set", "approval-window", "5"], "");
    assert_eq!(sandbox.ok(&["config", "get", "approval-window"], ""), "5\n");
}

#[test]
fn the_first_pin_is_free_and_changing_it_needs_the_owner() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["cred", "add", "box", "--host", "10.0.0.5"], "");
    let pinned = sandbox.ok(
        &["cred", "pin", "box", "--keys-stdin"],
        "10.0.0.5 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f\n",
    );
    assert!(pinned.contains("ssh-ed25519 SHA256:ZkAslGjFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA"));
    sandbox.ok(
        &["cred", "pin", "box", "--keys-stdin"],
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f\n",
    );
    let other = sandbox.run(
        &["cred", "pin", "box", "--keys-stdin"],
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8g\n",
    );
    assert_eq!(other.status.code(), Some(6));
    assert_eq!(sandbox.code(&["cred", "pin", "box", "--clear"]), 6);
    assert_ne!(sandbox.code(&["cred", "pin", "box", "--keys-stdin"]), 0);
}

#[test]
fn a_malformed_host_key_is_refused_and_the_first_pin_is_still_free() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["cred", "add", "box", "--host", "10.0.0.5"], "");
    let bad = sandbox.run(
        &["cred", "pin", "box", "--keys-stdin"],
        "10.0.0.5 ssh-ed25519 YWJj\n",
    );
    assert_eq!(bad.status.code(), Some(5), "an invalid value");
    // Nothing was pinned, so a good key is still the free first pin.
    let good = sandbox.ok(
        &["cred", "pin", "box", "--keys-stdin"],
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f\n",
    );
    assert!(good.contains("SHA256:ZkAslGjFiUHdGf/WUL8rQvkib4PTvQatUV0OUQSncCA"));
}

#[test]
fn http_stays_on_the_stored_host_and_asks_the_owner() {
    let sandbox = Sandbox::new();
    sandbox.stored("api", "api.example.com");
    assert_ne!(sandbox.code(&["http", "api", "evil.example/steal"]), 0);
    assert_ne!(
        sandbox.code(&["http", "api", "/x", "--header", "Authorization: Bearer y"]),
        0
    );
    assert_eq!(sandbox.code(&["http", "api", "/v1/items"]), 6);
    let log = sandbox.ok(&["cred", "log"], "");
    assert!(
        log.contains("http api for: GET auth=bearer https://api.example.com/v1/items"),
        "{log}"
    );
}

#[test]
fn sealing_needs_the_owner_and_doctor_reports_the_seal() {
    let sandbox = Sandbox::new();
    assert_eq!(sandbox.code(&["cred", "seal"]), 6);
    assert!(sandbox.ok(&["doctor"], "").contains("seal: "));
    assert!(
        sandbox
            .ok(&["cred", "log", "--verify"], "")
            .starts_with("log ")
    );
}
