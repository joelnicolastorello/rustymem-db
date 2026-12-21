//! Credential subcommands of the command line.

use std::ffi::OsString;
use std::path::PathBuf;

use clap::{Args, Subcommand};
use rustymem_domain::DEFAULT_SECRET_VARIABLE;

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
    /// Bind a credential to its host (`on`): only `rustymem ssh` and `rustymem http` use its
    /// secret, each against the stored host, and its host, port, user and kind stay as stored. `off` lets `cred exec` use it again, after the owner
    /// approves.
    Bind {
        name: String,
        #[arg(value_parser = ["on", "off"])]
        state: String,
    },
    /// Give every stored secret to a new build of rustymem installed at BINARY, which keeps them
    /// as its own; always asks the owner. On macOS the keychain then trusts that exact binary
    /// and no other build, even one signed with the same identity. The install scripts run it.
    /// A run cut short is resumed by the next one; exits 7 naming what is left.
    #[command(
        after_help = "With --in-place, this build moves the secrets that rustymem 0.8 and \
older kept in the keychain service every database shared into versioned entries of this \
database's own; the shared entry goes only after the new one is in use. With --shared, the older \
build at BINARY keeps them in that shared service again: the way back to 0.8, together with the \
copy of the database taken before the upgrade."
    )]
    Handover {
        /// The new rustymem binary (or, with --shared, the older one).
        #[arg(long, required_unless_present = "in_place")]
        to: Option<PathBuf>,
        /// Move the secrets still in the shared service of rustymem 0.8 into this database's
        /// own entries, with this build; asks nobody.
        #[arg(long, conflicts_with_all = ["to", "shared", "names"])]
        in_place: bool,
        /// Give the secrets to an older build in the shared service of rustymem 0.8.
        #[arg(long, requires = "to")]
        shared: bool,
        /// Only these credentials (by default every one with a stored secret).
        names: Vec<String>,
    },
    /// The receiving side of `cred handover`: keeps the secret read from standard input exactly
    /// as given in the entry the sender reserved and confirms it on standard output. Run by
    /// another build, not by hand.
    #[command(hide = true)]
    Receive {
        name: String,
        /// The sender database's keychain namespace (without it: the shared service of 0.8).
        #[arg(long, requires = "version")]
        namespace: Option<String>,
        /// The version the sender reserved.
        #[arg(long, requires = "namespace")]
        version: Option<u64>,
    },
    /// Record this database file as where its keychain entries live, after moving the file.
    /// A copy of a database (a backup opened elsewhere) reads secrets but never changes one;
    /// never claim a copy kept beside its original, which still uses the same entries (copy a
    /// database with `migrate export` and `migrate import` instead).
    Claim,
    /// Show the newest requests for secrets: when, what asked, for which credential and
    /// command, and whether the secret was handed out. Never shows a secret.
    Log {
        /// How many entries, 1 to 50.
        #[arg(short = 'n', long, default_value_t = 20)]
        limit: u32,
        /// Check instead that each sealed entry still follows the one before it.
        #[arg(long)]
        verify: bool,
    },
    /// Pin the ssh host keys `rustymem ssh` accepts for this credential.
    ///
    /// By default asks the host now (`ssh-keyscan`) and prints the fingerprints, to compare with
    /// the host's own (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` there). The first pin
    /// needs no approval; replacing or clearing pins asks the owner.
    Pin {
        name: String,
        /// Read the keys from standard input instead, one per line as ssh-keyscan prints them.
        #[arg(long)]
        keys_stdin: bool,
        /// Remove the pins.
        #[arg(long, conflicts_with = "keys_stdin")]
        clear: bool,
    },
    /// Seal the security settings, credential destinations and log as yours, after you
    /// approve. A later change made outside rustymem then shows in `doctor`, and while the seal
    /// is broken every use of a secret asks you and `cred exec` is off. Run it once after
    /// installing or reinstalling, and after `doctor` reports a broken seal you trust.
    Seal,
    /// Run a program with the secret in an environment variable.
    ///
    /// The secret goes from the keychain straight into the program's environment, so it never
    /// passes through a shell `$(...)`, the command line or the terminal. The program starts
    /// directly (no shell) with its arguments and the rest of the environment, and its exit code
    /// becomes this command's (128 plus the signal when a signal ended it). Other processes of
    /// the same user can read a running program's environment.
    #[command(after_help = "Example: rustymem cred exec box --env PGPASSWORD -- psql -h host db")]
    Exec {
        name: String,
        /// Variable that receives the secret.
        #[arg(long, value_name = "VAR", default_value = DEFAULT_SECRET_VARIABLE)]
        env: String,
        /// Write the secret and a newline to the program's standard input instead (`sudo -S`).
        #[arg(long, conflicts_with = "env")]
        stdin: bool,
        /// The program and its arguments, after `--`.
        #[arg(last = true, required = true, value_name = "PROGRAM [ARGS]...")]
        command: Vec<OsString>,
    },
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
    /// Bind the secret to the host: only `rustymem ssh` and `rustymem http` may use it (see `cred bind`).
    #[arg(long)]
    pub bound: bool,
}
