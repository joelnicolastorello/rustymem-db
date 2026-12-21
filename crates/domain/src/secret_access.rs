//! Rules for handing out secrets: the approval setting and the log of each request.

use crate::credential::CredentialName;
use crate::error::{DomainError, Field, Reason};
use crate::time::Timestamp;

const COMMAND_MAX: usize = 200;

/// How many entries the secret log keeps; older ones are dropped.
pub const SECRET_LOG_KEEP: u32 = 1000;

/// Whether every secret handed out needs the user's approval first; on unless the user turns it
/// off (a database made before 0.5.0 keeps the `off` it had, decision 0016).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum RevealConfirm {
    Off,
    #[default]
    On,
}

impl RevealConfirm {
    /// Parses `on` or `off`.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value.trim() {
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            _ => Err(DomainError::new(Field::SettingValue, Reason::Unknown)),
        }
    }

    /// The setting value.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// What asked for secrets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretAction {
    /// `cred show --reveal` printed one secret.
    Reveal,
    /// `cred exec` passed one secret to a command.
    Exec,
    /// `migrate export` sealed every secret into a bundle.
    MigrateExport,
    /// `config set reveal-confirm off` turned approvals off.
    DisableConfirm,
    /// `rustymem ssh` logged in to the credential's own host with it.
    Ssh,
    /// `cred bind NAME off` let `cred exec` use a bound credential again.
    Unbind,
    /// `cred handover --to BINARY` gave every secret to a new build, which stores them as its
    /// own (decision 0024).
    Handover,
    /// `rustymem http` sent one request to the credential's own host with it.
    Http,
    /// `cred pin` replaced or cleared the pinned host keys of a credential.
    Repin,
    /// `config set exec on` let `cred exec` hand secrets to programs again.
    EnableExec,
    /// `config set approval-window` let one approval cover more minutes.
    WidenWindow,
    /// `doctor --reseal` accepted the current settings and credentials as the owner's.
    Reseal,
    /// An assistant, through `rustymem agent`, changed the destination, the binding or the
    /// secret of a credential that has a secret (decision 0026).
    Manage,
}

impl SecretAction {
    /// Whether the owner must approve the action even with `reveal-confirm` off: printing a
    /// secret, sealing every secret into a bundle and every change that weakens a rule always
    /// ask; only using a secret (`cred exec`, `rustymem ssh`, `rustymem http`) follows
    /// `reveal-confirm`.
    #[must_use]
    pub const fn always_asks(self) -> bool {
        !self.uses_secret()
    }

    /// Whether the action uses one credential's secret, so one approval may cover it for
    /// `approval-window` minutes.
    #[must_use]
    pub const fn uses_secret(self) -> bool {
        matches!(self, Self::Exec | Self::Ssh | Self::Http)
    }

    /// Every action, for parsing.
    const ALL: [Self; 13] = [
        Self::Reveal,
        Self::Exec,
        Self::MigrateExport,
        Self::DisableConfirm,
        Self::Ssh,
        Self::Unbind,
        Self::Handover,
        Self::Http,
        Self::Repin,
        Self::EnableExec,
        Self::WidenWindow,
        Self::Reseal,
        Self::Manage,
    ];

    /// Parses a stored action name.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|action| action.as_str() == value)
            .ok_or(DomainError::new(Field::SecretAction, Reason::Unknown))
    }

    /// The action name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Reveal => "reveal",
            Self::Exec => "exec",
            Self::MigrateExport => "migrate-export",
            Self::DisableConfirm => "disable-confirm",
            Self::Ssh => "ssh",
            Self::Unbind => "unbind",
            Self::Handover => "handover",
            Self::Http => "http",
            Self::Repin => "repin",
            Self::EnableExec => "enable-exec",
            Self::WidenWindow => "widen-window",
            Self::Reseal => "reseal",
            Self::Manage => "manage",
        }
    }
}

/// How a request for secrets ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretOutcome {
    /// Approvals are off, so it went through without asking.
    Given,
    /// The user approved it.
    Approved,
    /// The user refused it, or the question timed out.
    Denied,
    /// Approvals are on and there was no way to ask, so it was refused.
    NoPrompt,
    /// An approval given within `approval-window` minutes covered it.
    Remembered,
}

impl SecretOutcome {
    /// Every outcome, for parsing.
    const ALL: [Self; 5] = [
        Self::Given,
        Self::Approved,
        Self::Denied,
        Self::NoPrompt,
        Self::Remembered,
    ];

    /// Parses a stored outcome name.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|outcome| outcome.as_str() == value)
            .ok_or(DomainError::new(Field::SecretOutcome, Reason::Unknown))
    }

    /// The outcome name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Given => "given",
            Self::Approved => "approved",
            Self::Denied => "denied",
            Self::NoPrompt => "no-prompt",
            Self::Remembered => "remembered",
        }
    }

    /// Whether the secret was handed out.
    #[must_use]
    pub const fn released(self) -> bool {
        matches!(self, Self::Given | Self::Approved | Self::Remembered)
    }
}

/// The command `cred exec` runs, safe to show in a dialog and to store: printable ASCII with
/// `<`, `>`, `&`, control and non-ASCII characters turned into `?`, runs of spaces made one, and
/// at most 200 characters; a longer command is cut and marked as cut.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommandLine {
    text: String,
    cut: bool,
}

impl CommandLine {
    /// Joins the program and its arguments with single spaces and cleans them; an argument that
    /// is empty or holds a space or a quote is shown in single quotes, as a shell would take it,
    /// so the boundaries between arguments stay visible.
    #[must_use]
    pub fn from_parts<'a>(parts: impl IntoIterator<Item = &'a str>) -> Self {
        let shown: Vec<String> = parts.into_iter().map(quoted).collect();
        Self::from_text(&shown.join(" "))
    }

    /// Cleans a command line already joined, such as a stored one.
    #[must_use]
    pub fn from_text(raw: &str) -> Self {
        Self::from_text_up_to(raw, COMMAND_MAX)
    }

    /// Like `from_text` with a longer limit, for a text that must be shown whole (the host keys
    /// of a new pin).
    #[must_use]
    pub fn from_text_up_to(raw: &str, max: usize) -> Self {
        let cleaned: String = raw.chars().map(clean_character).collect();
        let words: Vec<&str> = cleaned.split_whitespace().collect();
        let joined = words.join(" ");
        let cut = joined.chars().count() > max;
        let text = if cut {
            joined.chars().take(max).collect()
        } else if joined.is_empty() {
            "?".to_owned()
        } else {
            joined
        };
        Self { text, cut }
    }

    /// The cleaned command.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// Whether the command was longer than the limit and is shown cut.
    #[must_use]
    pub const fn is_cut(&self) -> bool {
        self.cut
    }
}

/// One argument as a shell would read it back: bare when that is unambiguous, else quoted.
fn quoted(part: &str) -> String {
    let plain = !part.is_empty()
        && !part
            .chars()
            .any(|c| c.is_whitespace() || c == '\'' || c == '"');
    if plain {
        part.to_owned()
    } else {
        format!("'{}'", part.replace('\'', "'\\''"))
    }
}

/// One character as it may be shown: spaces stay, safe printable ASCII stays, the rest is `?`.
fn clean_character(character: char) -> char {
    if character.is_whitespace() {
        ' '
    } else if character.is_ascii_graphic() && !"<>&".contains(character) {
        character
    } else {
        '?'
    }
}

/// One request for secrets: what asked, for which credential and command, and how it ended.
/// It never holds a secret.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretRequest {
    pub action: SecretAction,
    /// Empty for requests about every secret at once.
    pub credential: Option<CredentialName>,
    /// Only for `cred exec`: the program and its arguments.
    pub command: Option<CommandLine>,
}

impl SecretRequest {
    /// The request as the log keeps it: the dialog shows the whole command, the log only what
    /// identifies it. `cred exec` keeps the program and `rustymem ssh` the destination, with the
    /// count of the other words; `rustymem http` keeps the method, how the secret was sent
    /// (`auth=`) and the URL without user, query or fragment, which may carry data the caller
    /// put there; the body size and the header names are not kept.
    #[must_use]
    pub fn for_log(self) -> Self {
        let kept = match self.action {
            SecretAction::Exec => 1,
            SecretAction::Ssh => 2,
            SecretAction::Http => 0,
            _ => return self,
        };
        let command = self.command.as_ref().map(|command| {
            let words: Vec<&str> = command.as_str().split(' ').collect();
            let text = if kept == 0 {
                words
                    .iter()
                    .filter(|word| !word.starts_with("body=") && !word.starts_with("headers="))
                    .map(|word| bare_url(word))
                    .collect::<Vec<_>>()
                    .join(" ")
            } else if words.len() > kept {
                let left = words.len() - kept;
                format!("{} [{left} more words not logged]", words[..kept].join(" "))
            } else {
                words.join(" ")
            };
            CommandLine::from_text(&text)
        });
        Self { command, ..self }
    }
}

/// A URL without its user part, query or fragment; other words come back as they are.
fn bare_url(word: &str) -> String {
    let Some((scheme, rest)) = word.split_once("://") else {
        return word.to_owned();
    };
    let rest = rest.split(['?', '#']).next().unwrap_or_default();
    let (authority, path) = rest.split_once('/').map_or((rest, ""), |(a, p)| (a, p));
    let host = authority
        .rsplit_once('@')
        .map_or(authority, |(_, host)| host);
    if path.is_empty() && !rest.contains('/') {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}/{path}")
    }
}

/// A logged request with its moment and outcome.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SecretUse {
    pub at: Timestamp,
    pub request: SecretRequest,
    pub outcome: SecretOutcome,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        for action in SecretAction::ALL {
            assert_eq!(SecretAction::parse(action.as_str()).unwrap(), action);
        }
        for outcome in SecretOutcome::ALL {
            assert_eq!(SecretOutcome::parse(outcome.as_str()).unwrap(), outcome);
        }
        assert!(SecretAction::parse("steal").is_err());
        assert!(RevealConfirm::parse("maybe").is_err());
        assert_eq!(RevealConfirm::default(), RevealConfirm::On);
    }

    #[test]
    fn command_lines_are_cleaned_joined_and_cut() {
        let shown = CommandLine::from_parts(["/usr/bin/psql", "-h", "db  host", "x<y>&\u{e9}"]);
        assert_eq!(shown.as_str(), "/usr/bin/psql -h 'db host' x?y???");
        let bounds = CommandLine::from_parts(["printf", "a b", "", "it's"]);
        assert_eq!(bounds.as_str(), r"printf 'a b' '' 'it'\''s'");
        assert!(!shown.is_cut());
        let long = CommandLine::from_parts(["sh", "-c", &"a".repeat(300)]);
        assert!(long.is_cut());
        assert_eq!(long.as_str().chars().count(), 200);
        assert_eq!(CommandLine::from_text("\n\t").as_str(), "?");
        assert_eq!(CommandLine::from_text("a\tb\nc").as_str(), "a b c");
    }

    #[test]
    fn the_log_keeps_no_free_arguments_or_url_data() {
        let request = |action, command: &str| SecretRequest {
            action,
            credential: None,
            command: Some(CommandLine::from_text(command)),
        };
        let logged = |action, command| {
            request(action, command)
                .for_log()
                .command
                .unwrap()
                .as_str()
                .to_owned()
        };
        assert_eq!(
            logged(SecretAction::Exec, "psql -c select-token-123"),
            "psql [2 more words not logged]"
        );
        assert_eq!(
            logged(SecretAction::Ssh, "ssh root@10.0.0.5 echo private"),
            "ssh root@10.0.0.5 [2 more words not logged]"
        );
        assert_eq!(
            logged(
                SecretAction::Http,
                "GET https://me:pw@api.example/v1/x?key=abc#frag"
            ),
            "GET https://api.example/v1/x"
        );
        assert_eq!(
            logged(SecretAction::Http, "GET https://api.example?k=1"),
            "GET https://api.example"
        );
        assert_eq!(
            logged(
                SecretAction::Http,
                "POST auth=header:X-Api-Key body=5B https://api.example/v1?key=abc headers=Accept,X-Trace"
            ),
            "POST auth=header:X-Api-Key https://api.example/v1"
        );
        assert_eq!(logged(SecretAction::Exec, "/usr/bin/true"), "/usr/bin/true");
        assert_eq!(logged(SecretAction::Repin, "pin box"), "pin box");
    }

    #[test]
    fn only_given_and_approved_release_the_secret() {
        assert!(SecretOutcome::Given.released());
        assert!(SecretOutcome::Approved.released());
        assert!(!SecretOutcome::Denied.released());
        assert!(!SecretOutcome::NoPrompt.released());
    }
}
