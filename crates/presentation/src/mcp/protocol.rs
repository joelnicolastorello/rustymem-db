//! JSON-RPC 2.0 framing and method dispatch.

use serde_json::{Value, json};

use super::{McpPorts, resources, tools};
use crate::messages::mcp as text;

/// Newest protocol version first; an unsupported request gets the first one back.
const PROTOCOL_VERSIONS: [&str; 3] = ["2025-06-18", "2025-03-26", "2024-11-05"];

const PARSE_ERROR: i64 = -32700;
const INVALID_REQUEST: i64 = -32600;
const METHOD_NOT_FOUND: i64 = -32601;
pub(super) const INVALID_PARAMS: i64 = -32602;
pub(super) const INTERNAL_ERROR: i64 = -32603;

/// A JSON-RPC error: a code and a message.
pub(super) struct RpcError {
    pub code: i64,
    pub message: String,
}

impl RpcError {
    pub(super) fn new(code: i64, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
        }
    }
}

/// The reply to a line that is not valid UTF-8.
pub(super) fn parse_failure() -> Value {
    failure(&Value::Null, &RpcError::new(PARSE_ERROR, text::PARSE_ERROR))
}

/// Answers one request line; notifications and replies from the client get no answer.
pub(super) fn handle_line(ports: &McpPorts<'_>, line: &str) -> Option<Value> {
    let Ok(message) = serde_json::from_str::<Value>(line) else {
        return Some(failure(
            &Value::Null,
            &RpcError::new(PARSE_ERROR, text::PARSE_ERROR),
        ));
    };
    let Some(object) = message.as_object() else {
        return Some(failure(
            &Value::Null,
            &RpcError::new(INVALID_REQUEST, text::INVALID_REQUEST),
        ));
    };
    let id = object.get("id")?;
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        if object.contains_key("result") || object.contains_key("error") {
            return None;
        }
        return Some(failure(
            id,
            &RpcError::new(INVALID_REQUEST, text::INVALID_REQUEST),
        ));
    };
    let params = object.get("params").cloned().unwrap_or(Value::Null);
    Some(match dispatch(ports, method, params) {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err(error) => failure(id, &error),
    })
}

/// Runs a method and returns its result.
fn dispatch(ports: &McpPorts<'_>, method: &str, params: Value) -> Result<Value, RpcError> {
    match method {
        "initialize" => Ok(initialize(&params)),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(tools::list()),
        "tools/call" => tools::call(ports, params),
        "resources/list" => Ok(resources::list()),
        "resources/read" => resources::read(ports, params),
        other => Err(RpcError::new(
            METHOD_NOT_FOUND,
            text::method_not_found(other),
        )),
    }
}

/// The handshake reply: the requested version when supported, else the newest.
fn initialize(params: &Value) -> Value {
    let version = params
        .get("protocolVersion")
        .and_then(Value::as_str)
        .and_then(|asked| PROTOCOL_VERSIONS.into_iter().find(|known| *known == asked))
        .unwrap_or(PROTOCOL_VERSIONS[0]);
    json!({
        "protocolVersion": version,
        "capabilities": {"tools": {}, "resources": {}},
        "serverInfo": {"name": text::SERVER_NAME, "version": env!("CARGO_PKG_VERSION")},
    })
}

/// An error reply.
fn failure(id: &Value, error: &RpcError) -> Value {
    json!({
        "jsonrpc": "2.0",
        "id": id,
        "error": {"code": error.code, "message": error.message},
    })
}
