//! Tests of the MCP server's guards: the setting inside a read that counts, and strict UTF-8.

#![allow(
    clippy::unwrap_used,
    reason = "a failing step must stop the test loudly"
)]

use serde_json::{Value, json};

use super::{World, ask, call, exchange, exchange_bytes, text_of};

#[test]
fn a_show_checks_the_setting_inside_its_transaction_and_counts_nothing_once_off() {
    let world = World::default();
    let add = call(
        "add",
        &json!({"name": "box-notes", "topic": "infra", "description": "notes", "body": "secret text"}),
    );
    assert!(ask(&world, &add)["result"].get("isError").is_none());
    let show = call("show", &json!({"names": ["box-notes"]}));
    // Off between the request check and the transaction of the show.
    world.off_after.set(Some(2));
    let reply = exchange(&world, &[&show.to_string()]).remove(0);
    assert_eq!(reply["result"]["isError"], true);
    assert!(text_of(&reply).contains("off"), "{reply}");
    assert!(!text_of(&reply).contains("secret text"), "{reply}");
    assert_eq!(world.counted.get(), 0);
    // With the setting on, the same call returns the body and counts one read.
    world.off.set(false);
    world.off_after.set(None);
    let reply = ask(&world, &show);
    assert!(text_of(&reply).contains("secret text"), "{reply}");
    assert_eq!(world.counted.get(), 1);
}

#[test]
fn a_line_with_invalid_utf8_is_a_parse_error_and_stores_nothing() {
    let world = World::default();
    let add = call(
        "add",
        &json!({"name": "box-notes", "topic": "infra", "description": "notes", "body": "AxB"}),
    );
    let mut input = add.to_string().replace("AxB", "A\u{1}B").into_bytes();
    let at = input.iter().position(|byte| *byte == 1).unwrap();
    input[at] = 0xFF;
    input.extend_from_slice(b"\n{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"ping\"}\n");
    let replies = exchange_bytes(&world, input);
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert_eq!(replies[0]["id"], Value::Null);
    assert_eq!(replies[1]["result"], json!({}));
    assert!(world.memories.borrow().is_empty());
}
