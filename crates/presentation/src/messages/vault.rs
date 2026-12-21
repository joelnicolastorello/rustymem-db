//! Texts about the versioned keychain entries of each database (decision 0029).

use std::fmt::Write as _;

use rustymem_application::{HandedOver, VaultSummary};

/// A write refused because this file is a copy, or moved, since its namespace was claimed.
pub(crate) const FOREIGN_COPY: &str = "this database file is not where its keychain entries were claimed (a copy, or a file that moved): it reads secrets but changes none; after moving the database, run `rustymem cred claim`; to use a copy beside its original, copy it with `migrate export` and `migrate import` instead";

/// `cred handover --in-place` finished.
pub(crate) fn moved_in_place(outcome: &HandedOver) -> String {
    if outcome.moved.is_empty() {
        "no secret left in the shared keychain service of rustymem 0.8\n".to_owned()
    } else {
        format!(
            "secrets moved into this database's own keychain entries: {}\n",
            outcome.moved.len()
        )
    }
}

/// `cred claim` finished.
pub(crate) fn claimed(summary: &VaultSummary) -> String {
    format!(
        "this database file now holds keychain namespace {}\n",
        summary.namespace
    )
}

/// The `doctor` line about the keychain entries of this database.
pub(crate) fn namespace_line(summary: &VaultSummary) -> String {
    let mut line = format!("keychain entries: namespace {}", summary.namespace);
    if !summary.claimed_here {
        line.push_str("; this file is a copy or moved: secrets read-only (see `cred claim`)");
    }
    if summary.shared > 0 {
        let _ = write!(
            line,
            "; {} secrets still in the shared service of 0.8 (run `rustymem cred handover --in-place`)",
            summary.shared
        );
    }
    if summary.unsettled > 0 {
        let _ = write!(
            line,
            "; {} old entries wait to be deleted (the next run tries again)",
            summary.unsettled
        );
    }
    line.push('\n');
    line
}
