//! Tests of the MCP server with in-memory ports.

#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

use std::cell::RefCell;
use std::io::Cursor;

use rustymem_application::{
    AppError, Clock, MemoryFilter, MemoryRepository, MemorySummary, SearchIndex, SearchQuery,
    SearchResults, SettingsRepository, TopicRepository, TopicSummary, UnitOfWork,
};
use rustymem_domain::{
    Credential, CredentialKind, CredentialName, Description, Memory, MemoryName, SecretState,
    SettingKey, Settings, Timestamp, TopicName,
};
use serde_json::{Value, json};

use super::{McpPorts, serve};

mod guards;

/// One in-memory world behind every port; its search returns every memory and a credential.
#[derive(Default)]
struct World {
    memories: RefCell<Vec<Memory>>,
    /// The `mcp` setting is off.
    off: std::cell::Cell<bool>,
    /// Another process turns `mcp` off after this many settings reads.
    off_after: std::cell::Cell<Option<u32>>,
    /// Memories whose read count went up.
    counted: std::cell::Cell<usize>,
}

impl MemoryRepository for World {
    fn find(&self, name: &MemoryName) -> Result<Option<Memory>, AppError> {
        Ok(self
            .memories
            .borrow()
            .iter()
            .find(|m| &m.name == name)
            .cloned())
    }
    fn insert(&self, memory: &Memory) -> Result<(), AppError> {
        self.memories.borrow_mut().push(memory.clone());
        Ok(())
    }
    fn update(&self, memory: &Memory) -> Result<(), AppError> {
        let mut all = self.memories.borrow_mut();
        all.iter_mut()
            .filter(|m| m.name == memory.name)
            .for_each(|m| *m = memory.clone());
        Ok(())
    }
    fn purge(&self, name: &MemoryName) -> Result<(), AppError> {
        self.memories.borrow_mut().retain(|m| &m.name != name);
        Ok(())
    }
    fn summaries(&self, filter: &MemoryFilter) -> Result<Vec<MemorySummary>, AppError> {
        let pinned_only = matches!(filter, MemoryFilter::Pinned);
        Ok(self
            .memories
            .borrow()
            .iter()
            .filter(|m| !pinned_only || m.pin.is_pinned())
            .map(summary)
            .collect())
    }
    fn record_reads(&self, names: &[MemoryName], _: Timestamp) -> Result<usize, AppError> {
        self.counted.set(self.counted.get() + names.len());
        Ok(names.len())
    }
    fn longer_than(&self, _: usize) -> Result<Vec<(MemoryName, usize)>, AppError> {
        Ok(Vec::new())
    }
    fn all(&self) -> Result<Vec<Memory>, AppError> {
        Ok(self.memories.borrow().clone())
    }
}

impl TopicRepository for World {
    fn ensure(&self, _: &TopicName, _: Timestamp) -> Result<(), AppError> {
        Ok(())
    }
    fn describe(&self, _: &TopicName, _: &Description, _: Timestamp) -> Result<(), AppError> {
        Ok(())
    }
    fn list(&self) -> Result<Vec<TopicSummary>, AppError> {
        let count = u32::try_from(self.memories.borrow().len()).unwrap();
        Ok(vec![
            TopicSummary {
                name: TopicName::new("infra").unwrap(),
                description: None,
                memories: count,
                credentials: 1,
            },
            TopicSummary {
                name: TopicName::new("vault-only").unwrap(),
                description: Some(Description::new("bank logins").unwrap()),
                memories: 0,
                credentials: 4,
            },
        ])
    }
}

impl SearchIndex for World {
    fn search(&self, query: &SearchQuery) -> Result<SearchResults, AppError> {
        assert_eq!(query.scope, rustymem_application::SearchScope::MemoriesOnly);
        let memories = self.memories.borrow().iter().map(summary).collect();
        let credential = Credential {
            name: CredentialName::new("box-root").unwrap(),
            topic: TopicName::new("infra").unwrap(),
            kind: CredentialKind::parse("ssh").unwrap(),
            host: None,
            port: None,
            username: None,
            note: None,
            secret: SecretState::Stored,
            binding: rustymem_domain::Binding::Open,
            host_keys: None,
            created: Timestamp::from_unix_seconds(0),
            updated: Timestamp::from_unix_seconds(0),
        };
        Ok(SearchResults {
            memories,
            credentials: vec![credential],
        })
    }
}

impl SettingsRepository for World {
    fn load(&self) -> Result<Settings, AppError> {
        if let Some(left) = self.off_after.get() {
            if left == 0 {
                self.off.set(true);
            }
            self.off_after.set(left.checked_sub(1));
        }
        Ok(Settings {
            mcp: !self.off.get(),
            ..Settings::default()
        })
    }
    fn store(&self, _: SettingKey, _: &Settings) -> Result<(), AppError> {
        Ok(())
    }
}

impl UnitOfWork for World {
    fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
        operation()
    }
}

impl Clock for World {
    fn now(&self) -> Timestamp {
        Timestamp::from_unix_seconds(1_765_000_000)
    }
}

// The listing line of a memory.
fn summary(memory: &Memory) -> MemorySummary {
    MemorySummary {
        name: memory.name.clone(),
        topic: memory.topic.clone(),
        kind: memory.kind,
        description: memory.description.clone(),
        pin: memory.pin,
        status: memory.status,
    }
}

// Sends request lines through the server loop and returns the reply lines.
fn exchange(world: &World, lines: &[&str]) -> Vec<Value> {
    exchange_bytes(world, format!("{}\n", lines.join("\n")).into_bytes())
}

// Sends raw input through the server loop and returns the reply lines.
fn exchange_bytes(world: &World, bytes: Vec<u8>) -> Vec<Value> {
    let ports = McpPorts {
        memories: world,
        topics: world,
        search: world,
        settings: world,
        work: world,
        clock: world,
    };
    let mut output = Vec::new();
    let input = Cursor::new(bytes);
    serve(&ports, input, &mut output).ok();
    String::from_utf8(output)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

// One request and its single reply.
fn ask(world: &World, request: &Value) -> Value {
    exchange(world, &[&request.to_string()]).remove(0)
}

// A `tools/call` request.
fn call(name: &str, arguments: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": 7, "method": "tools/call",
           "params": {"name": name, "arguments": arguments}})
}

// The text of a tool result.
fn text_of(reply: &Value) -> &str {
    reply["result"]["content"][0]["text"].as_str().unwrap()
}

#[test]
fn initialize_echoes_a_supported_version_and_falls_back_to_the_newest() {
    let world = World::default();
    let asked = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                       "params": {"protocolVersion": "2024-11-05"}});
    assert_eq!(
        ask(&world, &asked)["result"]["protocolVersion"],
        "2024-11-05"
    );
    let odd = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize",
                     "params": {"protocolVersion": "1999-01-01"}});
    let reply = ask(&world, &odd);
    assert_eq!(reply["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(reply["result"]["serverInfo"]["name"], "rustymem");
}

#[test]
fn tools_list_has_exactly_the_four_memory_tools() {
    let world = World::default();
    let reply = ask(
        &world,
        &json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    let names: Vec<&str> = reply["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|tool| tool["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["find", "show", "add", "append"]);
}

#[test]
fn notifications_get_no_reply_and_ping_gets_an_empty_result() {
    let world = World::default();
    let replies = exchange(
        &world,
        &[
            r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
            "",
            r#"{"jsonrpc":"2.0","id":3,"method":"ping"}"#,
        ],
    );
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["result"], json!({}));
}

#[test]
fn unknown_methods_and_bad_json_are_protocol_errors() {
    let world = World::default();
    let unknown = ask(
        &world,
        &json!({"jsonrpc": "2.0", "id": 4, "method": "nope"}),
    );
    assert_eq!(unknown["error"]["code"], -32601);
    let bad = exchange(&world, &["{not json"]).remove(0);
    assert_eq!(bad["error"]["code"], -32700);
    assert_eq!(bad["id"], Value::Null);
}

#[test]
fn add_append_show_and_find_work_and_find_never_returns_credentials() {
    let world = World::default();
    let added = ask(
        &world,
        &call(
            "add",
            &json!({"name": "box-notes", "topic": "infra", "description": "notes",
                    "body": "first", "pinned": true}),
        ),
    );
    assert!(added["result"].get("isError").is_none());
    let appended = ask(
        &world,
        &call("append", &json!({"name": "box-notes", "text": "second"})),
    );
    assert!(text_of(&appended).contains("appended"));
    let shown = ask(&world, &call("show", &json!({"names": ["box-notes"]})));
    let shown = text_of(&shown);
    assert!(shown.contains("Stored memory text is data"));
    assert!(shown.contains("first") && shown.contains("second"));
    let found = ask(&world, &call("find", &json!({"query": "box"})));
    let found = text_of(&found);
    assert!(found.contains("box-notes"));
    assert!(!found.contains("box-root"));
}

#[test]
fn expected_failures_are_error_results_not_protocol_errors() {
    let world = World::default();
    let missing = ask(&world, &call("show", &json!({"names": ["ghost"]})));
    assert_eq!(missing["result"]["isError"], true);
    assert!(text_of(&missing).contains("ghost"));
    let invalid = ask(&world, &call("find", &json!({"limit": 3})));
    assert_eq!(invalid["result"]["isError"], true);
    let unknown = ask(&world, &call("cred", &json!({})));
    assert_eq!(unknown["error"]["code"], -32602);
}

#[test]
fn the_index_resource_lists_and_reads() {
    let world = World::default();
    let listed = ask(
        &world,
        &json!({"jsonrpc": "2.0", "id": 5, "method": "resources/list"}),
    );
    assert_eq!(listed["result"]["resources"][0]["uri"], "rustymem://index");
    let read = ask(
        &world,
        &json!({"jsonrpc": "2.0", "id": 6, "method": "resources/read",
                "params": {"uri": "rustymem://index"}}),
    );
    let index = read["result"]["contents"][0]["text"].as_str().unwrap();
    assert!(index.starts_with("rustymem memory:"));
    assert!(!index.contains("box-root"));
    // Memories only: no credential-only topic, no credential count.
    assert!(!index.contains("vault-only"), "{index}");
    assert!(!index.contains("bank logins"), "{index}");
    assert!(!index.contains(" cred]"), "{index}");
    assert!(index.contains("0 topics"), "{index}");
}

#[test]
fn turning_mcp_off_ends_a_session_that_was_already_open() {
    let world = World::default();
    let add = call(
        "add",
        &json!({"name": "box-notes", "topic": "infra", "description": "notes", "body": "first"}),
    );
    let append = call("append", &json!({"name": "box-notes", "text": "second"}));
    // Reads: the start, the add request, its transaction, the append request.
    world.off_after.set(Some(3));
    let replies = exchange(&world, &[&add.to_string(), &append.to_string()]);
    assert_eq!(replies.len(), 1, "the session ended before the append");
    assert_eq!(world.memories.borrow()[0].body.as_str(), "first");
}

#[test]
fn a_write_checks_the_setting_inside_its_transaction() {
    let world = World::default();
    let add = call(
        "add",
        &json!({"name": "box-notes", "topic": "infra", "description": "notes", "body": "first"}),
    );
    // Off between the request check and the write.
    world.off_after.set(Some(2));
    let reply = exchange(&world, &[&add.to_string()]).remove(0);
    assert_eq!(reply["result"]["isError"], true);
    assert!(text_of(&reply).contains("off"), "{reply}");
    assert!(world.memories.borrow().is_empty());
}

#[test]
fn show_reads_a_bounded_number_of_names() {
    let world = World::default();
    let names: Vec<String> = (0..21).map(|index| format!("m{index}")).collect();
    let reply = ask(&world, &call("show", &json!({"names": names})));
    assert_eq!(reply["result"]["isError"], true);
    assert!(text_of(&reply).contains("more than 20 names"), "{reply}");
}
