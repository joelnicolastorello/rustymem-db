//! Command line, hook entry points, rendering and messages of rustymem-db.

mod cli;
mod commands;
mod cred_cli;
mod hooks;
mod mcp;
mod messages;
mod render;
mod views;

pub use cli::{Cli, Command, ConfigAction, CredAction, MigrateAction, parse};
pub use commands::{Environment, Services, fail_startup, run};
pub use messages::{
    AGENT_NOT_UTF8, AGENT_REFUSED, AGENT_UNIX_ONLY, APPROVAL_ALLOW, APPROVAL_DENY,
    APPROVAL_TERMINAL_HINT, APPROVAL_TITLE, APPROVAL_YES, NO_HOME, approval_question, owner_reason,
};
