//! Command line definition.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;

use clap::{Args, Parser, Subcommand};

use crate::messages;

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
    Index,
    /// Search memories and credentials; every word must match, else any word.
    Find {
        #[arg(required = true)]
        words: Vec<String>,
        #[arg(short, long)]
        topic: Option<String>,
        /// Most results, 1 to 50 (default 5).
        #[arg(short = 'n', long)]
        limit: Option<u32>,
    },
    /// Print whole memories.
    Show {
        #[arg(required = true)]
        names: Vec<String>,
    },
    /// List active memories, optionally of one topic, pinned or archived.
    List {
        #[arg(short, long)]
        topic: Option<String>,
        #[arg(long)]
        pinned: bool,
        #[arg(long)]
        archived: bool,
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
    /// Check the database, the keychain and the settings.
    Doctor,
    /// Entry points for Claude Code hooks; they read the hook JSON from standard input.
    Hook {
        #[command(subcommand)]
        event: HookEvent,
    },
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

/// Credential subcommands.
#[derive(Debug, Subcommand)]
pub enum CredAction {
    /// Create or update a credential; given fields replace stored ones.
    Add(CredArgs),
    /// Show a credential; --reveal prints only its secret.
    Show {
        name: String,
        #[arg(long)]
        reveal: bool,
    },
    /// List credentials.
    List {
        #[arg(short, long)]
        topic: Option<String>,
    },
    /// Delete a credential and its secret.
    Rm { name: String },
}

/// Credential fields.
#[derive(Debug, Args)]
pub struct CredArgs {
    pub name: String,
    #[arg(short, long)]
    pub topic: Option<String>,
    /// ssh, http, database, api or other.
    #[arg(short, long)]
    pub kind: Option<String>,
    #[arg(long)]
    pub host: Option<String>,
    #[arg(long)]
    pub port: Option<u32>,
    #[arg(short, long)]
    pub user: Option<String>,
    #[arg(long)]
    pub note: Option<String>,
    /// Read the secret from standard input, or ask for it without echo at a terminal; it goes to
    /// the system keychain only.
    #[arg(long)]
    pub secret_stdin: bool,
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
    /// Remind to save memories after a busy stretch without saving.
    Stop,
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
