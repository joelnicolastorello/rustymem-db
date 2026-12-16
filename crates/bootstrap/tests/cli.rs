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

/// Writes a transcript with some tool calls, the last one optionally a memory write.
fn transcript(path: &Path, calls: usize, with_save: bool) {
    let lines: Vec<String> = (0..calls)
        .map(|index| {
            let command = if with_save && index == calls - 1 { "rustymem add x" } else { "ls" };
            format!(
                "{{\"type\":\"assistant\",\"message\":{{\"content\":[{{\"type\":\"tool_use\",\"name\":\"Bash\",\"input\":{{\"command\":\"{command}\"}}}}]}}}}\n"
            )
        })
        .collect();
    let mut file = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .unwrap();
    file.write_all(lines.concat().as_bytes()).unwrap();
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
fn the_session_index_stays_within_its_budget() {
    let sandbox = Sandbox::new();
    sandbox.ok(&["config", "set", "index-budget", "600"]);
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
    assert!(
        index.chars().count() <= 600,
        "{} chars",
        index.chars().count()
    );
    assert!(index.contains("more lines"), "{index}");
    let json: Value = serde_json::from_str(&sandbox.ok(&["--json", "index"])).unwrap();
    assert_eq!(json["pinned"].as_array().unwrap().len(), 40);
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
        dry.starts_with("dry run, nothing written: 2 new, 0 replaced, 1 skipped"),
        "{dry}"
    );
    assert!(
        sandbox
            .ok(&["import", source_arg, "--map", map_arg])
            .starts_with("2 new")
    );
    assert!(
        sandbox
            .ok(&["import", source_arg, "--map", map_arg])
            .starts_with("0 new, 2 replaced")
    );
    let rule = sandbox.ok(&["show", "rule"]);
    assert!(rule.contains("[user · feedback · pinned"), "{rule}");
    assert!(rule.contains("A rule: quoted"), "{rule}");
    let export = sandbox.path("export");
    sandbox.ok(&["export", export.to_str().unwrap()]);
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
    let input = format!(
        "{{\"session_id\":\"s1\",\"transcript_path\":\"{}\"}}",
        log.display()
    );
    transcript(&log, 30, false);
    let first = sandbox.ok_with(&["hook", "stop"], Some(&input));
    let block: Value = serde_json::from_str(&first).unwrap();
    assert_eq!(block["decision"], "block");
    assert_eq!(sandbox.ok_with(&["hook", "stop"], Some(&input)), "");
    transcript(&log, 30, true);
    assert_eq!(sandbox.ok_with(&["hook", "stop"], Some(&input)), "");
    sandbox.ok(&["config", "set", "autosave", "off"]);
    transcript(&log, 60, false);
    assert_eq!(sandbox.ok_with(&["hook", "stop"], Some(&input)), "");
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
    assert_eq!(sandbox.code(&["cred", "show", "box", "--reveal"]), 3);
    let json: Value = serde_json::from_str(&sandbox.ok(&["--json", "cred", "list"])).unwrap();
    assert_eq!(json[0]["has_secret"], false);
    assert_eq!(sandbox.code(&["cred", "add", "bad", "--port", "70000"]), 5);
}
