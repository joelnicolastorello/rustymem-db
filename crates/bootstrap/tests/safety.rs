//! End-to-end checks of the fixes of the 0.8.2 review: two databases that share one keychain
//! (a stand-in folder here), `doctor`, and inputs that must never be lost or cut silently.

#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

mod common;

use std::io::Write;
use std::path::PathBuf;
use std::process::{Output, Stdio};

/// Two databases in one folder that share one stand-in keychain, as two installations of one
/// user share the system keychain.
struct Shared {
    dir: tempfile::TempDir,
}

impl Shared {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    // Runs the binary on one of the databases, with approvals refused without asking.
    fn run(&self, db: &str, args: &[&str], stdin: &str) -> Output {
        let mut child = common::rustymem()
            .args(args)
            .env("RUSTYMEM_DB", self.path(db))
            .env("RUSTYMEM_TEST_VAULT", self.path("vault"))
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

    fn ok(&self, db: &str, args: &[&str], stdin: &str) -> String {
        let output = self.run(db, args, stdin);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?} failed: {error}");
        String::from_utf8(output.stdout).unwrap()
    }

    // The secret kept for a credential name in the shared stand-in keychain.
    fn kept(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.path("vault").join(format!("rustymem-db__{name}"))).ok()
    }

    // Every entry of the stand-in keychain.
    fn entries(&self) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(self.path("vault")).map_or_else(
            |_| Vec::new(),
            |dir| {
                dir.map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
                    .collect()
            },
        );
        names.sort();
        names
    }
}

#[test]
fn removing_metadata_in_one_database_keeps_the_secret_of_another() {
    let shared = Shared::new();
    shared.ok(
        "a.db",
        &["cred", "add", "box", "--secret-stdin"],
        "a-secret\n",
    );
    shared.ok("b.db", &["cred", "add", "box", "-t", "lab"], "");
    shared.ok("b.db", &["cred", "rm", "box"], "");
    assert_eq!(shared.kept("box").as_deref(), Some("a-secret"));
}

#[test]
fn doctor_never_writes_or_deletes_a_credential_secret() {
    let shared = Shared::new();
    // The name the probe used up to 0.8.2 is a valid credential name.
    let name = "rustymem-doctor-probe";
    shared.ok(
        "a.db",
        &["cred", "add", name, "--secret-stdin"],
        "a-secret\n",
    );
    let before = shared.entries();
    let report = shared.ok("b.db", &["doctor"], "");
    assert!(report.contains("keychain: ok"), "{report}");
    assert_eq!(shared.entries(), before);
    assert_eq!(shared.kept(name).as_deref(), Some("a-secret"));
}

#[test]
fn the_receiving_side_of_a_handover_keeps_the_bytes_and_confirms_them() {
    let shared = Shared::new();
    let receipt = shared.ok("new.db", &["cred", "receive", "box"], "key\r\n");
    assert_eq!(receipt, "received box 5\n");
    assert_eq!(shared.kept("box").as_deref(), Some("key\r\n"));
}
