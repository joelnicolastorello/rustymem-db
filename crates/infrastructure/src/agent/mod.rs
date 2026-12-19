//! `rustymem agent`: serves a sandboxed assistant over a Unix socket that only the user can reach
//! (decision 0023). The assistant's `rustymem` forwards its arguments; the agent, outside the
//! sandbox, runs the allowed ones as a child of its own binary and streams the output back.

mod client;
mod protocol;
mod server;

pub use client::forward_to_agent;
pub use server::AgentServer;

/// Set in the assistant's environment to the socket path: `rustymem` then forwards every command
/// to the agent instead of opening the database.
pub const AGENT_VARIABLE: &str = "RUSTYMEM_AGENT";

/// Set by the agent on the commands it runs; it only makes them stricter (`rustymem ssh` then
/// takes bound credentials only).
pub const CALLER_VARIABLE: &str = "RUSTYMEM_CALLER";

/// The value of [`CALLER_VARIABLE`] for commands the agent runs.
pub const CALLER_AGENT: &str = "agent";

/// Names the agent's own database for every command it runs, whatever the caller's environment.
pub(crate) const DATABASE_VARIABLE: &str = "RUSTYMEM_DB";

/// Largest request or line accepted: arguments and standard input together.
const MAX_LINE: u64 = 1024 * 1024;
