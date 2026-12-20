//! End-to-end check of `rustymem mcp` against a throwaway database.

#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

mod common;

use std::io::Write;
use std::process::{Output, Stdio};

use serde_json::{Value, json};

/// Runs the binary with a throwaway database, feeding it the lines on standard input.
fn run(db: &std::path::Path, args: &[&str], lines: &[Value]) -> Output {
    let mut child = common::rustymem()
        .arg("--db")
        .arg(db)
        .args(args)
        .env("RUSTYMEM_TEST_VAULT", db.with_extension("vault"))
        .env("RUSTYMEM_APPROVAL", "none")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    for line in lines {
        writeln!(input, "{line}").unwrap();
    }
    drop(input);
    child.wait_with_output().unwrap()
}

// One JSON-RPC request.
fn request(id: u32, method: &str, params: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
}

// The reply lines of a run; every standard output line must be JSON.
fn replies(output: &Output) -> Vec<Value> {
    String::from_utf8(output.stdout.clone())
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn the_server_initializes_lists_tools_adds_and_finds() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory.db");
    let add = json!({"name": "add", "arguments": {"name": "mcp-check", "topic": "tests",
        "description": "written through mcp", "body": "needle in the body"}});
    let output = run(
        &db,
        &["mcp"],
        &[
            request(1, "initialize", &json!({"protocolVersion": "2025-06-18"})),
            json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
            request(2, "tools/list", &json!({})),
            request(3, "tools/call", &add),
            request(
                4,
                "tools/call",
                &json!({"name": "find", "arguments": {"query": "written"}}),
            ),
            request(5, "resources/read", &json!({"uri": "rustymem://index"})),
        ],
    );
    assert!(output.status.success());
    let replies = replies(&output);
    assert_eq!(replies.len(), 5);
    assert_eq!(replies[0]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(replies[1]["result"]["tools"].as_array().unwrap().len(), 4);
    assert!(replies[2]["result"].get("isError").is_none());
    let found = replies[3]["result"]["content"][0]["text"].as_str().unwrap();
    assert!(found.contains("mcp-check"));
    let index = replies[4]["result"]["contents"][0]["text"]
        .as_str()
        .unwrap();
    assert!(index.contains("tests"));
}

#[test]
fn the_server_refuses_to_start_when_the_setting_is_off() {
    let dir = tempfile::tempdir().unwrap();
    let db = dir.path().join("memory.db");
    assert!(
        run(&db, &["config", "set", "mcp", "off"], &[])
            .status
            .success()
    );
    let output = run(&db, &["mcp"], &[]);
    assert_eq!(output.status.code(), Some(6));
    assert_eq!(output.stdout, b"");
    assert!(String::from_utf8_lossy(&output.stderr).contains("MCP server is off"));
    assert!(
        run(&db, &["config", "set", "mcp", "on"], &[])
            .status
            .success()
    );
    assert!(run(&db, &["mcp"], &[]).status.success());
}
