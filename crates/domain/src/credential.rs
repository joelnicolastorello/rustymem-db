//! Credential aggregate; the secret itself lives outside the database.

use std::fmt;

use crate::error::{DomainError, Field, Reason};
use crate::host_keys::HostKeys;
use crate::text::{Description, TopicName, check_line, check_slug};
use crate::time::Timestamp;

const HOST_MAX: usize = 253;
const USERNAME_MAX: usize = 128;
/// The largest secret kept, in bytes.
pub const SECRET_MAX_BYTES: usize = 8 * 1024;
const ENV_VAR_MAX: usize = 64;

/// Variable that `cred exec` fills when no other name is given.
pub const DEFAULT_SECRET_VARIABLE: &str = "RUSTYMEM_SECRET";

/// Unique name of a credential, also the key of its secret in the system keychain.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CredentialName(String);

impl CredentialName {
    /// Validates a credential name.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        check_slug(value, Field::CredentialName)?;
        Ok(Self(value.to_owned()))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How the credential is used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CredentialKind {
    Ssh,
    Http,
    Database,
    Api,
    Other,
}

impl CredentialKind {
    /// Parses a kind name.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value.trim() {
            "ssh" => Ok(Self::Ssh),
            "http" => Ok(Self::Http),
            "database" => Ok(Self::Database),
            "api" => Ok(Self::Api),
            "other" => Ok(Self::Other),
            _ => Err(DomainError::new(Field::CredentialKind, Reason::Unknown)),
        }
    }

    /// The kind name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Http => "http",
            Self::Database => "database",
            Self::Api => "api",
            Self::Other => "other",
        }
    }
}

/// Host name, address or URL without spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Host(String);

impl Host {
    /// Validates a host.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let trimmed = value.trim();
        check_line(trimmed, Field::Host, HOST_MAX)?;
        if trimmed.contains(char::is_whitespace) {
            return Err(DomainError::new(Field::Host, Reason::BadCharacter));
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// The host as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Network port from 1 to 65535.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Port(u16);

impl Port {
    /// Validates a port number.
    pub fn new(value: u32) -> Result<Self, DomainError> {
        match u16::try_from(value) {
            Ok(number) if number > 0 => Ok(Self(number)),
            _ => Err(DomainError::new(
                Field::Port,
                Reason::OutOfRange {
                    min: 1,
                    max: 65_535,
                },
            )),
        }
    }

    /// The port number.
    #[must_use]
    pub const fn get(self) -> u16 {
        self.0
    }
}

/// Account name used with the credential.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Username(String);

impl Username {
    /// Validates a user name.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let trimmed = value.trim();
        check_line(trimmed, Field::Username, USERNAME_MAX)?;
        Ok(Self(trimmed.to_owned()))
    }

    /// The user name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// A password, token or key; never printed by `Debug`.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretValue(String);

impl SecretValue {
    /// Validates a secret typed or piped in, dropping the line break that standard input adds
    /// at the end.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let trimmed = value.strip_suffix('\n').unwrap_or(value);
        let trimmed = trimmed.strip_suffix('\r').unwrap_or(trimmed);
        Self::from_stored(trimmed)
    }

    /// Validates a secret read back from a secret store exactly as it was kept: nothing is
    /// trimmed, so what was stored is what comes back.
    pub fn from_stored(value: &str) -> Result<Self, DomainError> {
        if value.is_empty() {
            return Err(DomainError::new(Field::Secret, Reason::Empty));
        }
        if value.len() > SECRET_MAX_BYTES {
            return Err(DomainError::new(
                Field::Secret,
                Reason::TooLong {
                    max: SECRET_MAX_BYTES,
                },
            ));
        }
        if value.contains('\0') {
            return Err(DomainError::new(Field::Secret, Reason::BadCharacter));
        }
        Ok(Self(value.to_owned()))
    }

    /// The secret in clear text, only for the keychain and for an explicit reveal.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretValue {
    // Hides the value in logs and panics.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretValue(<hidden>)")
    }
}

/// Name of an environment variable: `^[A-Za-z_][A-Za-z0-9_]{0,63}$`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EnvVarName(String);

impl EnvVarName {
    /// Validates a variable name.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let mut chars = value.chars();
        let Some(first) = chars.next() else {
            return Err(DomainError::new(Field::EnvVarName, Reason::Empty));
        };
        if value.len() > ENV_VAR_MAX {
            return Err(DomainError::new(
                Field::EnvVarName,
                Reason::TooLong { max: ENV_VAR_MAX },
            ));
        }
        let starts_well = first.is_ascii_alphabetic() || first == '_';
        if !starts_well || !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
            return Err(DomainError::new(Field::EnvVarName, Reason::BadCharacter));
        }
        Ok(Self(value.to_owned()))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether a secret was saved in the system keychain.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SecretState {
    Stored,
    Absent,
}

/// Where a credential's secret may go.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Binding {
    /// `cred exec` may hand it to a program the caller chooses.
    #[default]
    Open,
    /// Only rustymem's own connections use it, and only against the stored host, port and user
    /// (decision 0022).
    Bound,
}

/// Access data of a server, service or device; the secret is kept in the keychain.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credential {
    pub name: CredentialName,
    pub topic: TopicName,
    pub kind: CredentialKind,
    pub host: Option<Host>,
    pub port: Option<Port>,
    pub username: Option<Username>,
    pub note: Option<Description>,
    pub secret: SecretState,
    pub binding: Binding,
    /// The ssh host keys `rustymem ssh` accepts; none pinned means the user's own known hosts.
    pub host_keys: Option<HostKeys>,
    pub created: Timestamp,
    pub updated: Timestamp,
}

impl Credential {
    /// Binds the secret to the stored destination; a credential without a host cannot be bound.
    pub fn bind(&mut self) -> Result<(), DomainError> {
        if self.host.is_none() {
            return Err(DomainError::new(Field::Host, Reason::Empty));
        }
        self.binding = Binding::Bound;
        Ok(())
    }

    /// Whether both reach the same place: kind, host, port and user.
    #[must_use]
    pub fn same_destination(&self, other: &Self) -> bool {
        self.kind == other.kind
            && self.host == other.host
            && self.port == other.port
            && self.username == other.username
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn secrets_hide_in_debug_and_drop_the_final_line_break() {
        let secret = SecretValue::new("p4ss\n").unwrap();
        assert_eq!(secret.expose(), "p4ss");
        assert_eq!(format!("{secret:?}"), "SecretValue(<hidden>)");
        assert_eq!(SecretValue::new("\n").unwrap_err().reason, Reason::Empty);
    }

    #[test]
    fn a_stored_secret_comes_back_exactly_as_kept() {
        let kept = SecretValue::from_stored("line\n").unwrap();
        assert_eq!(kept.expose(), "line\n");
        assert_eq!(
            SecretValue::from_stored("").unwrap_err().reason,
            Reason::Empty
        );
    }

    #[test]
    fn variable_names_follow_the_shell_rule() {
        for good in ["RUSTYMEM_SECRET", "_x", "a1", &"A".repeat(64)] {
            assert!(EnvVarName::new(good).is_ok(), "{good}");
        }
        for bad in ["1BAD", "A-B", "A B", "ñ", "A=B", "A\0"] {
            assert_eq!(
                EnvVarName::new(bad).unwrap_err().reason,
                Reason::BadCharacter,
                "{bad}"
            );
        }
        assert_eq!(EnvVarName::new("").unwrap_err().reason, Reason::Empty);
        assert_eq!(
            EnvVarName::new(&"A".repeat(65)).unwrap_err().reason,
            Reason::TooLong { max: 64 }
        );
    }

    #[test]
    fn hosts_ports_and_kinds_are_checked() {
        assert!(Host::new("192.168.1.10").is_ok());
        assert_eq!(Host::new("a b").unwrap_err().reason, Reason::BadCharacter);
        assert_eq!(Port::new(22).unwrap().get(), 22);
        assert!(Port::new(0).is_err());
        assert!(Port::new(70_000).is_err());
        assert_eq!(CredentialKind::parse("ssh").unwrap(), CredentialKind::Ssh);
        assert!(CredentialKind::parse("ftp").is_err());
    }
}
