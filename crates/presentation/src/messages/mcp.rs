//! Texts of the MCP server: what the client reads in tool lists, results and errors.

pub(crate) const SERVER_NAME: &str = "rustymem";
pub(crate) const INDEX_RESOURCE_NAME: &str = "index";
pub(crate) const INDEX_RESOURCE_TEXT: &str = "Compact memory index, same as `rustymem index`";
pub(crate) const FIND_TEXT: &str = "Search memories by words";
pub(crate) const SHOW_TEXT: &str = "Read whole memories by name";
pub(crate) const ADD_TEXT: &str = "Save a new memory";
pub(crate) const APPEND_TEXT: &str = "Append text to a memory";

pub(crate) const PARSE_ERROR: &str = "parse error";
pub(crate) const INVALID_REQUEST: &str = "invalid request";
pub(crate) const INVALID_PARAMS: &str = "invalid params";
pub(crate) const UNKNOWN_TOOL: &str = "unknown tool";
pub(crate) const UNKNOWN_RESOURCE: &str = "unknown resource";

/// Exit code of a refusal, the same as a secret that was not handed out.
pub(crate) const REFUSED_EXIT: u8 = 6;

/// Reply to a method the server does not know.
pub(crate) fn method_not_found(method: &str) -> String {
    format!("method not found: {method}")
}

/// Tool arguments that do not fit the tool's input schema.
pub(crate) fn bad_arguments(detail: &str) -> String {
    format!("invalid arguments: {detail}")
}

/// Why `rustymem mcp` refuses to start.
pub(crate) fn disabled() -> String {
    "the MCP server is off (rustymem config set mcp on)".to_owned()
}

/// A failure while reading requests or writing replies.
pub(crate) fn io_failure(detail: &str) -> String {
    format!("MCP input or output failed: {detail}")
}

/// A request line longer than the limit.
pub(crate) fn line_too_long(max: usize) -> String {
    format!("MCP request longer than {max} bytes")
}
