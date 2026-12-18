//! The `rustymem://index` resource: the compact session index.

use rustymem_application::{AppError, MemoryFilter, SessionIndex};
use serde::Deserialize;
use serde_json::{Value, json};

use super::McpPorts;
use super::protocol::{INTERNAL_ERROR, INVALID_PARAMS, RpcError};
use crate::messages::mcp as text;
use crate::{messages, render};

/// Address of the index resource.
const INDEX_URI: &str = "rustymem://index";

#[derive(Deserialize)]
struct ReadParams {
    uri: String,
}

/// The `resources/list` result.
pub(super) fn list() -> Value {
    json!({"resources": [{
        "uri": INDEX_URI,
        "name": text::INDEX_RESOURCE_NAME,
        "description": text::INDEX_RESOURCE_TEXT,
        "mimeType": "text/plain",
    }]})
}

/// The `resources/read` result for the index.
pub(super) fn read(ports: &McpPorts<'_>, params: Value) -> Result<Value, RpcError> {
    let ReadParams { uri } = serde_json::from_value(params)
        .map_err(|_| RpcError::new(INVALID_PARAMS, text::INVALID_PARAMS))?;
    if uri != INDEX_URI {
        return Err(RpcError::new(INVALID_PARAMS, text::UNKNOWN_RESOURCE));
    }
    let index = session_index(ports)
        .map_err(|error| RpcError::new(INTERNAL_ERROR, messages::error(&error)))?;
    Ok(json!({"contents": [{
        "uri": INDEX_URI,
        "mimeType": "text/plain",
        "text": render::index(&index),
    }]}))
}

// The index without a working folder, so it needs no credential port.
fn session_index(ports: &McpPorts<'_>) -> Result<SessionIndex, AppError> {
    Ok(SessionIndex {
        pinned: ports.memories.summaries(&MemoryFilter::Pinned)?,
        here: None,
        topics: ports.topics.list()?,
        budget: ports.settings.load()?.index_budget,
    })
}
