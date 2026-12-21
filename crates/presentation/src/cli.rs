//! Command line definition.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use crate::messages;

pub use crate::cred_cli::{CredAction, CredArgs};

/// Long-term memory for AI coding assistants, stored in SQLite.
#[derive(Debug, Parser)]
#[command(name = "rustymem", version, about, after_help = messages::EXIT_CODES)]
pub struct Cli {
    /// Database file; by default `memory.db` in the platform data folder.
    #[arg(long, global = true, value_name = "FILE", env = "RUSTYMEM_DB")]
    pub db: Option<PathBuf>,
    /// Print JSON instead of compact text.
    #[arg(long, global = true)]
    pub json: bool,
    #[command(subcommand)]
    pub command: Command,
}

/// Subcommands.
#[derive(Debug, Subcommand)]
pub enum Command {
    /// Print the compact index that the session start hook loads.
    Index {
        /// Print the index as a session started in this folder would see it.
        #[arg(long, value_name = "PATH")]
        here: Option<PathBuf>,
    },
    /// Search memories and credentials; every word must match, else any word.
    Find {
        #[arg(required = true)]
        words: Vec<String>,
        #[arg(short, long)]
        topic: Option<String>,
        /// Most memories and, apart, most credentials, 1 to 50 each (default 5).
        #[arg(short = 'n', long)]
        limit: Option<u32>,
    },
    /// Print whole memories, at most 20 names a call (a repeated name counts and prints once).
    Show {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// List active memories, or only one topic, the pinned, the archived or the unused ones
    /// (one filter at a time).
    List {
        #[arg(short, long, conflicts_with_all = ["unused", "pinned", "archived"])]
        topic: Option<String>,
        #[arg(long, conflicts_with_all = ["unused", "archived"])]
        pinned: bool,
        #[arg(long, conflicts_with = "unused")]
        archived: bool,
        /// Only active, unpinned memories not read for a while (a memory never read: not
        /// updated), oldest first; an update after the last read does not count (decision 0012).
        #[arg(long)]
        unused: bool,
        /// With --unused: days without a read, 1 to 3650 (default 60).
        #[arg(long, requires = "unused")]
        days: Option<u32>,
    },
    /// Add a memory; `--body -` reads the body from standard input.
    Add(AddArgs),
    /// Change fields of a memory.
    Edit(EditArgs),
    /// Append a paragraph to a memory; `-` reads it from standard input.
    Append { name: String, text: String },
    /// Archive a memory (it can be restored), or delete it with --purge.
    Rm {
        name: String,
        #[arg(long)]
        purge: bool,
    },
    /// Bring back an archived memory.
    Restore { name: String },
    /// List topics, show one, or describe one.
    Topics {
        #[command(subcommand)]
        action: Option<TopicAction>,
    },
    /// Credentials: metadata in the database, secrets in the system keychain.
    Cred {
        #[command(subcommand)]
        action: CredAction,
    },
    /// List, read or change settings.
    Config {
        #[command(subcommand)]
        action: Option<ConfigAction>,
    },
    /// Import Markdown memory files, such as a Claude Code memory folder.
    Import(ImportArgs),
    /// Export memories, topics and credential metadata (never secrets) as Markdown into a new or
    /// empty folder.
    Export { dir: PathBuf },
    /// Write a consistent copy of the database to a new file.
    Backup { file: PathBuf },
    /// Move the whole installation (database and keychain secrets) to a new machine or a reinstall
    /// in one file. The file holds the secrets encrypted with a passphrase: a lost passphrase
    /// means a lost file.
    Migrate {
        #[command(subcommand)]
        action: MigrateAction,
    },
    /// Check the database, the keychain and the settings.
    Doctor,
    /// Serve memories to MCP clients over standard input and output; never credentials.
    Mcp,
    /// Serve an assistant that runs in a sandbox without the database or the keychain.
    ///
    /// Listens on a Unix socket only you can open (macOS and Linux). Start the assistant with
    /// `RUSTYMEM_AGENT` set to that socket: its `rustymem` then forwards each command here. The
    /// agent runs memory commands, credential metadata, `cred bind`, `cred pin`, and `rustymem
    /// ssh` and `rustymem http` with bound credentials; it refuses `cred exec`, `cred rm`,
    /// `cred handover`, `cred seal`, `migrate`, `export`, `import`, `backup`, `config set` and
    /// `--db`. Approvals still ask you (Touch ID on macOS).
    Agent {
        /// The socket; by default `agent.sock` next to the default database.
        #[arg(long, value_name = "PATH")]
        socket: Option<PathBuf>,
    },
    /// Run one command on a credential's own host over ssh, logging in with its password.
    ///
    /// rustymem builds the whole ssh command line: the stored host, port and user, no
    /// configuration file, no keys, agents or forwardings. Only the remote command is yours. The
    /// password reaches ssh's prompt through rustymem's own one-time askpass channel, never a
    /// variable or argument, and the output hides it. With pinned host keys (`cred pin`) ssh
    /// accepts only those; otherwise a new host is learned once and a changed key refused. Works
    /// with bound and open credentials (macOS and Linux).
    #[command(after_help = "Example: rustymem ssh proxmox -- pct list")]
    Ssh {
        name: String,
        /// The remote command and its arguments, after `--`.
        #[arg(last = true, required = true, value_name = "COMMAND [ARGS]...")]
        command: Vec<OsString>,
    },
    /// Send one HTTPS request to a credential's own host, with its secret.
    ///
    /// The URL is always `https://` plus the stored host and port; only the path, method and
    /// extra headers are yours. The secret goes into the request as `--auth` says, through the
    /// system curl configured on its standard input (no curlrc, no redirects, HTTPS only), and
    /// the reply hides it. Exits with curl's code.
    #[command(
        after_help = "Example: rustymem http jellyfin --auth header=X-Emby-Token /System/Info"
    )]
    Http {
        name: String,
        /// The path and query, starting with `/`.
        path: String,
        /// GET, POST, PUT, PATCH, DELETE or HEAD.
        #[arg(long, default_value = "GET")]
        method: String,
        /// An extra header `Name: value`; repeatable. Never Authorization or Host.
        #[arg(long = "header", value_name = "HEADER")]
        headers: Vec<String>,
        /// How the secret is sent: bearer, basic (with the stored user) or header=NAME.
        #[arg(long, default_value = "bearer")]
        auth: String,
        /// Send standard input as the request body.
        #[arg(long)]
        data_stdin: bool,
    },
    /// Entry points for Claude Code hooks; they read the hook JSON from standard input.
    Hook {
        #[command(subcommand)]
        event: HookEvent,
    },
}

/// What `migrate` does.
#[derive(Debug, Subcommand)]
pub enum MigrateAction {
    /// Write the database and every keychain secret into a new file sealed with a passphrase
    /// (Argon2id and XChaCha20-Poly1305). Lose the passphrase and the file cannot be opened.
    Export(MigrateExportArgs),
    /// Restore a bundle into an empty database. With --replace the current database is copied
    /// next to itself first (`memory-before-import-<unix seconds>.db`) and then replaced.
    Import(MigrateImportArgs),
}

/// Arguments of `migrate export`.
#[derive(Debug, Args)]
pub struct MigrateExportArgs {
    /// New file; an existing one is never overwritten.
    pub file: PathBuf,
    /// Read the passphrase from standard input (one trailing line break is dropped) instead of
    /// asking twice on the terminal.
    #[arg(long)]
    pub passphrase_stdin: bool,
}

/// Arguments of `migrate import`.
#[derive(Debug, Args)]
pub struct MigrateImportArgs {
    /// Bundle written by `migrate export`.
    pub file: PathBuf,
    /// Read the passphrase from standard input (one trailing line break is dropped) instead of
    /// asking on the terminal.
    #[arg(long)]
    pub passphrase_stdin: bool,
    /// Replace a database that already holds memories or credentials, keeping a copy of it first.
    #[arg(long)]
    pub replace: bool,
}

/// Fields of a new memory.
#[derive(Debug, Args)]
pub struct AddArgs {
    pub name: String,
    #[arg(short, long)]
    pub topic: String,
    /// user, feedback, project or reference.
    #[arg(short, long, default_value = "reference")]
    pub kind: String,
    /// One line, shown in indexes and search results.
    #[arg(short, long)]
    pub description: String,
    /// Body text; `-` reads it from standard input.
    #[arg(short, long)]
    pub body: Option<String>,
    /// Load the description at every session start.
    #[arg(long)]
    pub pin: bool,
    /// Overwrite a memory with the same name.
    #[arg(long)]
    pub replace: bool,
}

/// Fields to change; the rest stay as they are.
#[derive(Debug, Args)]
pub struct EditArgs {
    pub name: String,
    #[arg(short, long)]
    pub topic: Option<String>,
    #[arg(short, long)]
    pub kind: Option<String>,
    #[arg(short, long)]
    pub description: Option<String>,
    /// New body; `-` reads it from standard input.
    #[arg(short, long)]
    pub body: Option<String>,
    #[arg(long, conflicts_with = "unpin")]
    pub pin: bool,
    #[arg(long)]
    pub unpin: bool,
}

/// Topic subcommands.
#[derive(Debug, Subcommand)]
pub enum TopicAction {
    /// Memories and credentials of a topic.
    Show { name: String },
    /// Create a topic or change its one-line description.
    Set { name: String, description: String },
}

/// Settings subcommands.
#[derive(Debug, Subcommand)]
pub enum ConfigAction {
    /// Print one setting.
    Get { key: String },
    /// Change one setting.
    Set { key: String, value: String },
}

/// What to import.
#[derive(Debug, Args)]
pub struct ImportArgs {
    pub dir: PathBuf,
    /// File with lines `name topic [pin]` that sets topics and pins.
    #[arg(long)]
    pub map: Option<PathBuf>,
    /// Topic for files without one.
    #[arg(long, default_value = "general")]
    pub topic: String,
    /// Replace memories that are already stored; by default they are kept.
    #[arg(long)]
    pub replace: bool,
    /// Validate and count without writing.
    #[arg(long)]
    pub dry_run: bool,
}

/// Hook events.
#[derive(Debug, Clone, Copy, Subcommand)]
pub enum HookEvent {
    /// Print the memory index into the new session.
    SessionStart,
    /// Count the work of the turn that ended; it never reminds.
    Stop,
    /// Nudge Claude to save memories after a stretch of work without saving.
    UserPromptSubmit,
}

/// Parses the arguments; help, version and usage errors come back as an exit code to return.
pub fn parse(args: impl IntoIterator<Item = OsString>) -> Result<Cli, ExitCode> {
    Cli::try_parse_from(args).map_err(|error| {
        let code = u8::try_from(error.exit_code()).unwrap_or(2);
        if error.print().is_err() {
            return ExitCode::from(1);
        }
        ExitCode::from(code)
    })
}

#[cfg(test)]
mod tests {
    use clap::CommandFactory;
    use rustymem_application::MAX_SHOWN_NAMES;

    use super::Cli;

    #[test]
    fn the_show_help_states_the_name_limit() {
        let mut command = Cli::command();
        let help = command
            .find_subcommand_mut("show")
            .map_or_default(|show| show.render_help().to_string());
        assert!(
            help.contains(&format!("at most {MAX_SHOWN_NAMES} names")),
            "{help}"
        );
    }
}
