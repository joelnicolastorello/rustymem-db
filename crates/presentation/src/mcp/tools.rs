//! The four tools: find, show, add and append; memories only.

use rustymem_application::{
    AddMemory, AddMemoryInput, AppError, AppendMemory, MemoryQueries, Search, SearchInput,
    SearchScope,
};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::McpPorts;
use super::protocol::{INVALID_PARAMS, RpcError};
use crate::messages::mcp as text;
use crate::{messages, render};

/// Memory kind of a memory saved through MCP, as `rustymem add` defaults it.
const DEFAULT_KIND: &str = "reference";

#[derive(Deserialize)]
struct CallParams {
    name: String,
    #[serde(default)]
    arguments: Value,
}

#[derive(Deserialize)]
struct FindArgs {
    query: String,
    topic: Option<String>,
    limit: Option<u32>,
}

#[derive(Deserialize)]
struct ShowArgs {
    names: Vec<String>,
}

#[derive(Deserialize)]
struct AddArgs {
    name: String,
    topic: String,
    description: String,
    body: String,
    #[serde(default)]
    pinned: bool,
}

#[derive(Deserialize)]
struct AppendArgs {
    name: String,
    text: String,
}

/// The `tools/list` result; kept small because clients load it into every session.
pub(super) fn list() -> Value {
    let string = json!({"type": "string"});
    json!({"tools": [
        tool("find", text::FIND_TEXT, &json!({
            "query": string,
            "topic": string,
            "limit": {"type": "integer"},
        }), &["query"]),
        tool("show", text::SHOW_TEXT, &json!({
            "names": {"type": "array", "items": string},
        }), &["names"]),
        tool("add", text::ADD_TEXT, &json!({
            "name": string,
            "topic": string,
            "description": string,
            "body": string,
            "pinned": {"type": "boolean"},
        }), &["name", "topic", "description", "body"]),
        tool("append", text::APPEND_TEXT, &json!({
            "name": string,
            "text": string,
        }), &["name", "text"]),
    ]})
}

// One tool entry with its input schema.
fn tool(name: &str, description: &str, properties: &Value, required: &[&str]) -> Value {
    json!({
        "name": name,
        "description": description,
        "inputSchema": {"type": "object", "properties": properties, "required": required},
    })
}

/// Runs a tool; an unknown tool is a protocol error, anything else a result.
pub(super) fn call(ports: &McpPorts<'_>, params: Value) -> Result<Value, RpcError> {
    let CallParams { name, arguments } = serde_json::from_value(params)
        .map_err(|_| RpcError::new(INVALID_PARAMS, text::INVALID_PARAMS))?;
    let outcome = match name.as_str() {
        "find" => with_args(arguments, |args| find(ports, args)),
        "show" => parsed(arguments).and_then(|args| while_enabled(ports, || show(ports, &args))),
        "add" => parsed(arguments).and_then(|args| while_enabled(ports, || add(ports, &args))),
        "append" => {
            parsed(arguments).and_then(|args| while_enabled(ports, || append(ports, &args)))
        }
        _ => return Err(RpcError::new(INVALID_PARAMS, text::UNKNOWN_TOOL)),
    };
    Ok(match outcome {
        Ok(output) => json!({"content": [{"type": "text", "text": output}]}),
        Err(message) => json!({"content": [{"type": "text", "text": message}], "isError": true}),
    })
}

// Reads the arguments, runs the tool and turns every failure into the text of an error result.
fn with_args<A: DeserializeOwned>(
    arguments: Value,
    run: impl FnOnce(A) -> Result<String, AppError>,
) -> Result<String, String> {
    run(parsed(arguments)?).map_err(|error| messages::error(&error))
}

// The arguments of a tool, or the text of an error result.
fn parsed<A: DeserializeOwned>(arguments: Value) -> Result<A, String> {
    serde_json::from_value(arguments).map_err(|error| text::bad_arguments(&error.to_string()))
}

// Runs a write, or a read that counts reads, in one transaction that reads the `mcp` setting
// first, so nothing happens once the owner turned the server off, even in a session opened before.
fn while_enabled(
    ports: &McpPorts<'_>,
    write: impl FnOnce() -> Result<String, AppError>,
) -> Result<String, String> {
    let mut write = Some(write);
    let mut done = None;
    let mut off = false;
    let result = ports.work.run(&mut || {
        if !ports.settings.load()?.mcp {
            off = true;
            return Err(AppError::Conflict);
        }
        if let Some(write) = write.take() {
            done = Some(write()?);
        }
        Ok(())
    });
    match (off, result, done) {
        (true, _, _) => Err(text::disabled()),
        (false, Ok(()), Some(output)) => Ok(output),
        (false, Err(error), _) => Err(messages::error(&error)),
        (false, Ok(()), None) => Err(messages::error(&AppError::Conflict)),
    }
}

/// `find`: memories only, so credentials never change which memories come back; any
/// credential an index returns anyway is dropped before rendering.
fn find(ports: &McpPorts<'_>, args: FindArgs) -> Result<String, AppError> {
    let mut results = Search::new(ports.search).run(&SearchInput {
        text: args.query,
        topic: args.topic,
        limit: args.limit,
        scope: SearchScope::MemoriesOnly,
    })?;
    results.credentials.clear();
    Ok(render::results(&results))
}

/// `show`: whole memories, at most `MAX_SHOWN_NAMES` names a call, so one request cannot load
/// every body at once.
fn show(ports: &McpPorts<'_>, args: &ShowArgs) -> Result<String, AppError> {
    let memories = MemoryQueries::new(ports.memories, ports.clock).show(&args.names, ports.work)?;
    Ok(render::memories(&memories))
}

/// `add`: a new memory; an existing name is refused.
fn add(ports: &McpPorts<'_>, args: &AddArgs) -> Result<String, AppError> {
    let input = AddMemoryInput {
        name: args.name.clone(),
        topic: args.topic.clone(),
        kind: DEFAULT_KIND.to_owned(),
        description: args.description.clone(),
        body: args.body.clone(),
        pinned: args.pinned,
        replace: false,
    };
    let memory =
        AddMemory::new(ports.memories, ports.topics, ports.work, ports.clock).execute(&input)?;
    Ok(messages::saved(
        messages::Done::MemorySaved,
        memory.name.as_str(),
    ))
}

/// `append`: a paragraph at the end of a memory.
fn append(ports: &McpPorts<'_>, args: &AppendArgs) -> Result<String, AppError> {
    let memory = AppendMemory::new(ports.memories, ports.work, ports.clock)
        .execute(&args.name, &args.text)?;
    Ok(messages::saved(
        messages::Done::MemoryAppended,
        memory.name.as_str(),
    ))
}
