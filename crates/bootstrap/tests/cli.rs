//! End-to-end checks of the `rustymem` binary against throwaway databases.

#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

use serde_json::Value;

/// A temporary folder with its own database.
struct Sandbox {
    dir: tempfile::TempDir,
}

impl Sandbox {
    fn new() -> Self {
        Self {
            dir: tempfile::tempdir().unwrap(),
        }
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    fn run(&self, args: &[&str], stdin: Option<&str>) -> Output {
        let mut child = Command::new(env!("CARGO_BIN_EXE_rustymem"))
            .args(args)
            .env("RUSTYMEM_DB", self.path("memory.db"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut input = child.stdin.take().unwrap();
        input
            .write_all(stdin.unwrap_or_default().as_bytes())
            .unwrap();
        drop(input);
        child.wait_with_output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        self.ok_with(args, None)
    }

    fn ok_with(&self, args: &[&str], stdin: Option<&str>) -> String {
        let output = self.run(args, stdin);
        let error = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{args:?} failed: {error}");
        String::from_utf8(output.stdout).unwrap()
    }

    fn code(&self, args: &[&str]) -> i32 {
        self.run(args, None).status.code().unwrap()
    }
}

/// Appends one assistant tool call per shell command to a transcript.
fn transcript(path: &Path, commands: &[&str]) {
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    for command in commands {
        let line = serde_json::json!({
            "type": "assistant",
            "message": {"content": [
                {"type": "tool_use", "name": "Bash", "input": {"command": command}}
            ]}
        });
        writeln!(file, "{line}").unwrap();
    }
}

/// The hook JSON of a stop in session `s1`.
fn stop_input(log: &Path) -> String {
    serde_json::json!({"session_id": "s1", "transcript_path": log}).to_string()
}

#[test]
fn memory_lifecycle() {
    let sandbox = Sandbox::new();
    sandbox.ok(&[
        "add",
        "blind-user",
        "-t",
        "user",
        "-k",
        "user",
        "-d",
        "Uses a screen reader",
        "--pin",
    ]);
    sandbox.ok_with(
        &[
            "add",
            "wsus",
            "-t",
            "work",
            "-d",
            "WSUS server índice",
            "-b",
            "-",
        ],
        Some("Port 8531.\n"),
    );
    sandbox.ok(&["append", "wsus", "Runs on Alma Linux."]);
    sandbox.ok(&["edit", "wsus", "-k", "project", "--pin"]);
    let shown = sandbox.ok(&["show", "wsus", "blind-user"]);
    assert!(
        shown.contains("## wsus [work · project · pinned"),
        "{shown}"
    );
    assert!(
        shown.contains("Port 8531.\n\nRuns on Alma Linux."),
        "{shown}"
    );
    assert!(shown.contains("## blind-user"), "{shown}");
    assert!(
        sandbox
            .ok(&["find", "indice"])
            .starts_with("- wsus [work pinned]")
    );
    assert!(
        sandbox
            .ok(&["find", "nothing-like-this"])
            .starts_with("No matches")
    );
}

#[test]
fn archive_restore_and_purge() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["add", "wsus", "-t", "work", "-d", "WSUS server", "--pin"]);
    sandbox.ok(&["rm", "wsus"]);
    assert!(!sandbox.ok(&["list"]).contains("wsus"));
    assert!(
        sandbox
            .ok(&["list", "--archived"])
            .contains("wsus [work pinned archived]")
    );
    sandbox.ok(&["restore", "wsus"]);
    assert!(sandbox.ok(&["list"]).contains("wsus"));
    sandbox.ok(&["rm", "wsus", "--purge"]);
    assert_eq!(sandbox.code(&["show", "wsus"]), 3);
}

#[test]
fn errors_have_documented_exit_codes() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["add", "one", "-t", "general", "-d", "first"]);
    assert_eq!(
        sandbox.code(&["add", "one", "-t", "general", "-d", "again"]),
        4
    );
    assert_eq!(
        sandbox.code(&["add", "Bad Name", "-t", "general", "-d", "x"]),
        5
    );
    assert_eq!(
        sandbox.code(&["add", "two", "-t", "general", "-k", "note", "-d", "x"]),
        5
    );
    assert_eq!(sandbox.code(&["show", "missing"]), 3);
    assert_eq!(sandbox.code(&["no-such-command"]), 2);
    sandbox.ok(&["add", "one", "-t", "general", "-d", "replaced", "--replace"]);
    assert!(sandbox.ok(&["show", "one"]).contains("replaced"));
}

#[test]
fn pinned_memories_always_show_and_topics_fit_the_budget() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["config", "set", "index-budget", "600"]);
    for number in 0..30 {
        let topic = format!("topic-{number}");
        sandbox.ok(&[
            "add",
            &format!("note-{number}"),
            "-t",
            &topic,
            "-d",
            "A note",
        ]);
    }
    sandbox.ok(&["add", "rule", "-t", "rules", "-d", "A pinned rule", "--pin"]);
    let index = sandbox.ok(&["index"]);
    assert!(index.chars().count() <= 600, "{index}");
    assert!(index.contains("- rule: A pinned rule"), "{index}");
    assert!(index.contains("more lines"), "{index}");
    for number in 0..40 {
        let name = format!("rule-{number}");
        sandbox.ok(&[
            "add",
            &name,
            "-t",
            "rules",
            "-d",
            "A pinned rule with a fairly long line",
            "--pin",
        ]);
    }
    let index = sandbox.ok(&["index"]);
    assert!(index.contains("- rule-39: A pinned rule"), "{index}");
    assert!(index.contains("Pinned memories alone take"), "{index}");
    let doctor = sandbox.ok(&["doctor"]);
    assert!(doctor.contains("of 600 characters"), "{doctor}");
    let json: Value = serde_json::from_str(&sandbox.ok(&["--json", "index"])).unwrap();
    assert_eq!(json["pinned"].as_array().unwrap().len(), 41);
}

#[test]
fn import_and_export_round_trip() {
    let sandbox = Sandbox::new();
    let source = sandbox.path("source");
    fs::create_dir(&source).unwrap();
    fs::write(source.join("MEMORY.md"), "- index file, skipped\n").unwrap();
    fs::write(
        source.join("rule.md"),
        "---\nname: rule\ndescription: \"A rule: quoted\"\nmetadata:\n  type: feedback\n---\n\nBody.\n",
    )
    .unwrap();
    fs::write(source.join("plain.md"), "No front matter here.\n").unwrap();
    fs::write(source.join("Bad Name.md"), "---\nname: Bad Name\n---\nx\n").unwrap();
    fs::write(sandbox.path("map.txt"), "# name topic pin\nrule user pin\n").unwrap();
    let source_arg = source.to_str().unwrap();
    let map_arg = sandbox.path("map.txt");
    let map_arg = map_arg.to_str().unwrap();
    let dry = sandbox.ok(&["import", source_arg, "--map", map_arg, "--dry-run"]);
    assert!(
        dry.starts_with("dry run, nothing written: 2 new, 0 replaced, 0 kept, 1 skipped"),
        "{dry}"
    );
    assert!(
        sandbox
            .ok(&["import", source_arg, "--map", map_arg])
            .starts_with("2 new")
    );
    let again = sandbox.ok(&["import", source_arg, "--map", map_arg]);
    assert!(again.starts_with("0 new, 0 replaced, 2 kept"), "{again}");
    let replaced = sandbox.ok(&["import", source_arg, "--map", map_arg, "--replace"]);
    assert!(
        replaced.starts_with("0 new, 2 replaced, 0 kept"),
        "{replaced}"
    );
    let rule = sandbox.ok(&["show", "rule"]);
    assert!(rule.contains("[user · feedback · pinned"), "{rule}");
    assert!(rule.contains("A rule: quoted"), "{rule}");
    let export = sandbox.path("export");
    sandbox.ok(&["export", export.to_str().unwrap()]);
    assert_eq!(sandbox.code(&["export", export.to_str().unwrap()]), 4);
    let copy = Sandbox::new();
    let memories = export.join("memories");
    assert!(
        copy.ok(&["import", memories.to_str().unwrap()])
            .starts_with("2 new")
    );
    assert_eq!(copy.ok(&["show", "rule"]), rule);
}

#[test]
fn the_stop_hook_reminds_once_and_respects_saves() {
    let sandbox = Sandbox::new();
    let log = sandbox.path("session.jsonl");
    let input = stop_input(&log);
    transcript(&log, &["ls"; 30]);
    let first = sandbox.ok_with(&["hook", "stop"], Some(&input));
    let block: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(block["decision"], "block");
    assert_eq!(sandbox.ok_with(&["hook", "stop"], Some(&input)), "");
    let mut saved_last = vec!["ls"; 29];
    saved_last.push("rustymem add x -t general -d y");
    transcript(&log, &saved_last);
    assert_eq!(sandbox.ok_with(&["hook", "stop"], Some(&input)), "");
    sandbox.ok(&["config", "set", "autosave", "off"]);
    transcript(&log, &["ls"; 60]);
    assert_eq!(sandbox.ok_with(&["hook", "stop"], Some(&input)), "");
}

#[test]
fn only_calls_after_the_last_save_count_and_reads_are_not_saves() {
    let sandbox = Sandbox::new();
    let log = sandbox.path("session.jsonl");
    let input = stop_input(&log);
    let mut reads = vec!["sshpass -p \"$(rustymem cred show box --reveal)\" ssh root@10.0.0.1"];
    reads.extend(["rustymem find ssh"; 24]);
    transcript(&log, &reads);
    assert!(
        sandbox
            .ok_with(&["hook", "stop"], Some(&input))
            .contains("block")
    );
    let mut early_save = vec!["rustymem append x more"];
    early_save.extend(["ls"; 25]);
    transcript(&log, &early_save);
    assert!(
        sandbox
            .ok_with(&["hook", "stop"], Some(&input))
            .contains("block")
    );
}

#[test]
fn hooks_never_fail_the_session() {
    let sandbox = Sandbox::new();
    assert!(
        sandbox
            .ok_with(&["hook", "session-start"], Some("not json"))
            .contains("rustymem memory")
    );
    let broken = Command::new(env!("CARGO_BIN_EXE_rustymem"))
        .args(["hook", "session-start"])
        .env("RUSTYMEM_DB", sandbox.dir.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(broken.status.code(), Some(0));
    let told = String::from_utf8(broken.stdout).unwrap();
    assert!(told.contains("rustymem memory: unavailable"), "{told}");
    let relative = "{\"session_id\":\"s\",\"transcript_path\":\"relative.jsonl\"}";
    assert_eq!(sandbox.ok_with(&["hook", "stop"], Some(relative)), "");
}

#[test]
fn credentials_keep_metadata_without_secrets() {
    let sandbox = Sandbox::new();
    sandbox.ok(&[
        "cred", "add", "box", "-t", "work", "-k", "ssh", "--host", "10.0.0.5", "--port", "22",
        "-u", "root",
    ]);
    sandbox.ok(&["cred", "add", "box", "--note", "lab server"]);
    let shown = sandbox.ok(&["cred", "show", "box"]);
    assert!(
        shown.contains("host: 10.0.0.5\nport: 22\nuser: root\nsecret: none\nnote: lab server"),
        "{shown}"
    );
    assert!(
        sandbox
            .ok(&["find", "lab"])
            .contains("* cred box [work] ssh root@10.0.0.5:22: lab server")
    );
    // Not found where a keychain exists; a failure where there is none (headless Linux).
    assert_ne!(sandbox.code(&["cred", "show", "box", "--reveal"]), 0);
    let json: Value = serde_json::from_str(&sandbox.ok(&["--json", "cred", "list"])).unwrap();
    assert_eq!(json[0]["has_secret"], false);
    assert_eq!(sandbox.code(&["cred", "add", "bad", "--port", "70000"]), 5);
}

#[test]
fn backups_copy_the_database_and_keep_the_newest_daily_ones() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["add", "note", "-t", "general", "-d", "Kept in the copy"]);
    let copy = sandbox.path("copies/one.db");
    let copy_arg = copy.to_str().unwrap();
    sandbox.ok(&["backup", copy_arg]);
    assert_eq!(sandbox.code(&["backup", copy_arg]), 4);
    assert!(
        sandbox
            .ok(&["--db", copy_arg, "show", "note"])
            .contains("Kept in the copy")
    );
    let daily = sandbox.path("daily");
    fs::create_dir(&daily).unwrap();
    for file in ["memory-2000-01-01.db", "memory-2000-01-02.db", "notes.txt"] {
        fs::write(daily.join(file), "x").unwrap();
    }
    assert_eq!(sandbox.code(&["config", "set", "backup-dir", "daily"]), 5);
    sandbox.ok(&["config", "set", "backup-dir", daily.to_str().unwrap()]);
    sandbox.ok(&["config", "set", "backup-keep", "2"]);
    sandbox.ok_with(&["hook", "session-start"], Some("{}"));
    sandbox.ok_with(&["hook", "session-start"], Some("{}"));
    let mut files: Vec<String> = fs::read_dir(&daily)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().into_string().unwrap())
        .collect();
    files.sort();
    assert_eq!(files.len(), 3, "{files:?}");
    assert_eq!(files[0], "memory-2000-01-02.db");
    assert!(files[1].starts_with("memory-20") && files[1] != files[0]);
    assert_eq!(files[2], "notes.txt");
    let today = daily.join(&files[1]);
    assert!(
        sandbox
            .ok(&["--db", today.to_str().unwrap(), "show", "note"])
            .contains("Kept")
    );
    assert!(sandbox.ok(&["doctor"]).contains("daily backups: 2 in"));
}
