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
pub use commands::{Environment, Services, fail_startup, forwarded_input, run};
pub use messages::{
    AGENT_NOT_UTF8, AGENT_REFUSED, AGENT_UNIX_ONLY, APPROVAL_ALLOW, APPROVAL_DENY,
    APPROVAL_TERMINAL_HINT, APPROVAL_TITLE, APPROVAL_YES, NO_HOME, TEST_VAULT_UNSUPPORTED,
    TEST_VAULT_WITH_AGENT, approval_question, owner_reason,
};
/// The tag of a database's own backup folder, for [`Environment`].
pub use rustymem_domain::BackupOwner;
