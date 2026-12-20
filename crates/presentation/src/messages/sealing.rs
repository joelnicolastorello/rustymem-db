//! Texts about the integrity seal, pinned host keys and the log chain.

use std::fmt::Write;

use rustymem_application::{Integrity, LogChain, Pinned};

/// What `cred pin` did.
pub(crate) fn pinned(outcome: &Pinned) -> String {
    let name = outcome.name.as_str();
    if outcome.fingerprints.is_empty() {
        return format!(
            "host keys cleared: {name}; `rustymem ssh` trusts your known hosts again\n"
        );
    }
    let mut text = format!(
        "host keys pinned: {name}; `rustymem ssh` accepts only these. Compare them with the host's own (`ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` there):\n"
    );
    for fingerprint in &outcome.fingerprints {
        let _ = writeln!(text, "  {fingerprint}");
    }
    text
}

/// What `cred seal` did.
pub(crate) const SEALED: &str = "sealed: the security settings, credential destinations and log are now yours; a change made outside rustymem will show in `rustymem doctor`\n";

/// The `cred log --verify` answer.
pub(crate) fn log_chain(chain: LogChain) -> String {
    match chain {
        LogChain::Intact { sealed } => {
            format!("log intact: {sealed} sealed entries follow each other\n")
        }
        LogChain::Broken { from_newest } => format!(
            "log broken: entry {from_newest} from the newest was changed, or one before it removed, outside rustymem\n"
        ),
        LogChain::Unsealed => {
            "log not sealed: no sealed entry yet, or no seal key (`rustymem cred seal`)\n"
                .to_owned()
        }
    }
}

/// The seal line of `doctor`.
pub(crate) fn seal_line(state: Integrity) -> &'static str {
    match state {
        Integrity::Intact => "seal: intact\n",
        Integrity::Unsealed => {
            "seal: not sealed; run `rustymem cred seal` so a change made outside rustymem shows here\n"
        }
        Integrity::Tampered => {
            "seal: BROKEN: the security settings, a credential's destination, a remembered approval or the log changed outside rustymem, or the seal key is gone; until `rustymem cred seal`, every use of a secret asks and `cred exec` is off\n"
        }
        Integrity::Unavailable => "seal: unavailable (no secret store for its key)\n",
        Integrity::Unverified => {
            "seal: cannot be checked: the database was sealed but its key cannot be read now; until it can, every use of a secret asks, `cred exec` is off and credential or settings changes are refused\n"
        }
    }
}
