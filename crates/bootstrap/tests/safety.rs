//! End-to-end checks of where secrets are kept: two databases that share one keychain (a
//! stand-in folder here), `doctor`, the receiving side of a handover, a copy of a database, and
//! the move of the secrets rustymem 0.8 kept in the shared service (decision 0029).

#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

mod common;

use std::fmt::Write as _;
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

    // The secret a database keeps for a name, in its own namespace (its current version).
    fn kept(&self, db: &str, name: &str) -> Option<String> {
        let (namespace, version) = self.current(db, name)?;
        let file = format!("rustymem-db.{namespace}__{name}#{version}");
        std::fs::read_to_string(self.path("vault").join(file)).ok()
    }

    // The secret kept for a name in the shared service of rustymem 0.8.
    fn kept_shared(&self, name: &str) -> Option<String> {
        std::fs::read_to_string(self.path("vault").join(format!("rustymem-db__{name}"))).ok()
    }

    // A database's namespace and the current version of a name.
    fn current(&self, db: &str, name: &str) -> Option<(String, i64)> {
        let connection = rusqlite::Connection::open(self.path(db)).unwrap();
        connection
            .query_row(
                "SELECT i.namespace, v.version FROM installation AS i, secret_versions AS v
                 WHERE v.credential = ?1",
                [name],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .ok()
    }

    fn sql(&self, db: &str, statement: &str) {
        rusqlite::Connection::open(self.path(db))
            .unwrap()
            .execute_batch(statement)
            .unwrap();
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
fn two_databases_keep_secrets_of_the_same_name_apart() {
    let shared = Shared::new();
    shared.ok(
        "a.db",
        &["cred", "add", "box", "--secret-stdin"],
        "a-secret\n",
    );
    shared.ok(
        "b.db",
        &["cred", "add", "box", "--secret-stdin"],
        "b-secret\n",
    );
    assert_eq!(shared.kept("a.db", "box").as_deref(), Some("a-secret"));
    assert_eq!(shared.kept("b.db", "box").as_deref(), Some("b-secret"));
    shared.ok("b.db", &["cred", "rm", "box"], "");
    assert_eq!(shared.kept("a.db", "box").as_deref(), Some("a-secret"));
    assert_eq!(shared.entries().len(), 1, "only a's entry is left");
}

#[test]
fn a_rotation_leaves_only_the_new_entry() {
    let shared = Shared::new();
    shared.ok("a.db", &["cred", "add", "box", "--secret-stdin"], "one\n");
    shared.ok("a.db", &["cred", "add", "box", "--secret-stdin"], "two\n");
    assert_eq!(shared.kept("a.db", "box").as_deref(), Some("two"));
    assert_eq!(shared.entries().len(), 1);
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
    assert!(
        report.contains("keychain: ok (store, read and delete)\nkeychain entries: namespace "),
        "{report}"
    );
    assert_eq!(shared.entries(), before);
    assert_eq!(shared.kept("a.db", name).as_deref(), Some("a-secret"));
}

#[test]
fn the_receiving_side_of_an_old_build_keeps_the_bytes_in_the_shared_service() {
    let shared = Shared::new();
    let receipt = shared.ok("new.db", &["cred", "receive", "box"], "key\r\n");
    assert_eq!(receipt, "received box 5\n");
    assert_eq!(shared.kept_shared("box").as_deref(), Some("key\r\n"));
}

#[test]
fn the_receiving_side_writes_the_reserved_entry_once() {
    let shared = Shared::new();
    let namespace = "0123456789abcdef0123456789abcdef";
    let args = [
        "cred",
        "receive",
        "box",
        "--namespace",
        namespace,
        "--version",
        "3",
    ];
    assert_eq!(shared.ok("new.db", &args, "key"), "received box 3\n");
    let file = shared
        .path("vault")
        .join(format!("rustymem-db.{namespace}__box#3"));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "key");
    assert!(!shared.run("new.db", &args, "other").status.success());
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "key");
    let bad = [
        "cred",
        "receive",
        "box",
        "--namespace",
        "../x",
        "--version",
        "3",
    ];
    assert!(!shared.run("new.db", &bad, "key").status.success());
}

#[test]
fn a_copy_of_a_database_reads_but_changes_no_secret_until_it_is_claimed() {
    let shared = Shared::new();
    shared.ok("a.db", &["cred", "add", "box", "--secret-stdin"], "kept\n");
    std::fs::copy(shared.path("a.db"), shared.path("copy.db")).unwrap();
    let refused = shared.run("copy.db", &["cred", "rm", "box"], "");
    assert_eq!(refused.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("cred claim"));
    assert_eq!(shared.kept("a.db", "box").as_deref(), Some("kept"));
    let report = shared.ok("copy.db", &["doctor"], "");
    assert!(report.contains("copy or moved"), "{report}");
    // Moved for good: the original is gone and the copy claims the entries.
    std::fs::remove_file(shared.path("a.db")).unwrap();
    shared.ok("copy.db", &["cred", "claim"], "");
    shared.ok(
        "copy.db",
        &["cred", "add", "box", "--secret-stdin"],
        "new\n",
    );
    assert_eq!(shared.kept("copy.db", "box").as_deref(), Some("new"));
    assert_eq!(shared.entries().len(), 1);
}

#[test]
fn eighty_two_secrets_of_rustymem_0_8_move_in_place_and_a_cut_run_resumes() {
    let shared = Shared::new();
    shared.ok("a.db", &["topics"], "");
    let vault = shared.path("vault");
    std::fs::create_dir_all(&vault).unwrap();
    let mut rows =
        String::from("INSERT INTO topics (name, created_at, updated_at) VALUES ('work', 1, 1);");
    for index in 0..82 {
        let name = format!("cred-{index:02}");
        let _ = write!(
            rows,
            "INSERT INTO credentials (name, topic_id, kind, has_secret, created_at, updated_at)
             VALUES ('{name}', 1, 'other', 1, 1, 1);"
        );
        // One secret is missing from the keychain, as a locked or refused entry would be.
        if index != 41 {
            std::fs::write(
                vault.join(format!("rustymem-db__{name}")),
                format!("s-{index}"),
            )
            .unwrap();
        }
    }
    shared.sql("a.db", &rows);
    let report = shared.ok("a.db", &["doctor"], "");
    assert!(
        report.contains("82 secrets still in the shared service"),
        "{report}"
    );
    let cut = shared.run("a.db", &["cred", "handover", "--in-place"], "");
    assert_eq!(cut.status.code(), Some(7));
    assert!(String::from_utf8_lossy(&cut.stderr).contains("pending cred-41"));
    assert_eq!(shared.kept("a.db", "cred-00").as_deref(), Some("s-0"));
    assert!(
        shared.kept_shared("cred-00").is_none(),
        "a moved secret leaves the shared service"
    );
    std::fs::write(vault.join("rustymem-db__cred-41"), "s-41").unwrap();
    let done = shared.ok("a.db", &["cred", "handover", "--in-place"], "");
    assert!(done.contains(": 1"), "{done}");
    for index in 0..82 {
        let name = format!("cred-{index:02}");
        assert_eq!(shared.kept("a.db", &name), Some(format!("s-{index}")));
        assert!(shared.kept_shared(&name).is_none());
    }
    assert_eq!(shared.entries().len(), 82);
}

#[test]
fn a_refused_handover_leaves_every_entry_and_the_shared_way_back_needs_a_binary() {
    let shared = Shared::new();
    shared.ok("a.db", &["cred", "add", "box", "--secret-stdin"], "kept\n");
    let before = shared.entries();
    let binary = env!("CARGO_BIN_EXE_rustymem");
    for args in [
        vec!["cred", "handover", "--to", binary],
        vec!["cred", "handover", "--to", binary, "--shared"],
    ] {
        assert_eq!(
            shared.run("a.db", &args, "").status.code(),
            Some(6),
            "{args:?}"
        );
        assert_eq!(shared.entries(), before);
    }
    let without = shared.run("a.db", &["cred", "handover", "--shared"], "");
    assert!(!without.status.success());
    let both = shared.run(
        "a.db",
        &["cred", "handover", "--in-place", "--to", binary],
        "",
    );
    assert!(!both.status.success());
    assert_eq!(shared.kept("a.db", "box").as_deref(), Some("kept"));
}

#[test]
fn a_secret_handed_over_by_rustymem_0_8_goes_to_the_shared_service_not_to_the_scratch_database() {
    let shared = Shared::new();
    // What 0.8 runs, after deleting its own entry: `cred add` on a new throwaway database.
    let scratch = shared.path("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let db = scratch.join("handover.db");
    let mut child = common::rustymem()
        .args([
            "--db",
            db.to_str().unwrap(),
            "cred",
            "add",
            "box",
            "--secret-stdin",
        ])
        .env("RUSTYMEM_TEST_VAULT", shared.path("vault"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(b"key\r\n").unwrap();
    assert!(child.wait().unwrap().success());
    assert_eq!(shared.kept_shared("box").as_deref(), Some("key\r\n"));
    assert_eq!(shared.entries().len(), 1);
    // The same command on a database that already exists is an ordinary `cred add`.
    let mut again = common::rustymem()
        .args([
            "--db",
            db.to_str().unwrap(),
            "cred",
            "add",
            "other",
            "--secret-stdin",
        ])
        .env("RUSTYMEM_TEST_VAULT", shared.path("vault"))
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    again.stdin.take().unwrap().write_all(b"x").unwrap();
    assert!(again.wait().unwrap().success());
    assert!(shared.kept_shared("other").is_none());
    assert_eq!(shared.entries().len(), 2);
}
