//! The parts of a `rustymem http` request (decision 0025): the caller picks the method, the path,
//! extra headers and how the secret is sent, never the scheme, the host or the port.

use crate::error::{DomainError, Field, Reason};

const MAX_PATH: usize = 2048;
const MAX_HEADER: usize = 1024;
const MAX_HEADERS: usize = 16;

/// Headers the caller may not set: rustymem sets the secret and the destination itself.
const RESERVED: [&str; 5] = [
    "authorization",
    "proxy-authorization",
    "host",
    "proxy-connection",
    "connection",
];

/// The request method.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HttpMethod {
    Get,
    Post,
    Put,
    Patch,
    Delete,
    Head,
}

impl HttpMethod {
    const ALL: [Self; 6] = [
        Self::Get,
        Self::Post,
        Self::Put,
        Self::Patch,
        Self::Delete,
        Self::Head,
    ];

    /// Parses a method name in any case.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|method| method.as_str().eq_ignore_ascii_case(raw.trim()))
            .ok_or(DomainError::new(Field::HttpRequest, Reason::Unknown))
    }

    /// The method name in capitals.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Get => "GET",
            Self::Post => "POST",
            Self::Put => "PUT",
            Self::Patch => "PATCH",
            Self::Delete => "DELETE",
            Self::Head => "HEAD",
        }
    }
}

/// A path with an optional query, starting with `/`: visible ASCII without quotes, backslashes,
/// spaces or a fragment.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpPath(String);

impl HttpPath {
    /// Parses and checks a path.
    pub fn new(raw: &str) -> Result<Self, DomainError> {
        if !raw.starts_with('/') {
            return Err(DomainError::new(Field::HttpRequest, Reason::NotAbsolute));
        }
        if raw.len() > MAX_PATH {
            return Err(DomainError::new(
                Field::HttpRequest,
                Reason::TooLong { max: MAX_PATH },
            ));
        }
        let allowed = |c: char| c.is_ascii_graphic() && !"\"\\#<>`{}|^".contains(c);
        if !raw.chars().all(allowed) {
            return Err(DomainError::new(Field::HttpRequest, Reason::BadCharacter));
        }
        Ok(Self(raw.to_owned()))
    }

    /// The path as given.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One extra header, `Name: value`, never one that carries a secret or the destination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeaderLine(String);

impl HeaderLine {
    /// Parses and checks one header.
    pub fn new(raw: &str) -> Result<Self, DomainError> {
        let (name, value) = raw
            .split_once(':')
            .ok_or(DomainError::new(Field::HttpRequest, Reason::Empty))?;
        check_name(name)?;
        let value = value.trim();
        if raw.len() > MAX_HEADER {
            return Err(DomainError::new(
                Field::HttpRequest,
                Reason::TooLong { max: MAX_HEADER },
            ));
        }
        if !value.chars().all(|c| c == ' ' || c.is_ascii_graphic()) || value.contains('"') {
            return Err(DomainError::new(Field::HttpRequest, Reason::BadCharacter));
        }
        Ok(Self(format!("{name}: {value}")))
    }

    /// Checks a list of headers.
    pub fn all(raw: &[String]) -> Result<Vec<Self>, DomainError> {
        if raw.len() > MAX_HEADERS {
            return Err(DomainError::new(
                Field::HttpRequest,
                Reason::TooMany { max: MAX_HEADERS },
            ));
        }
        raw.iter().map(|line| Self::new(line)).collect()
    }

    /// The header line.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// How the secret goes into the request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HttpAuth {
    /// `Authorization: Bearer SECRET`.
    Bearer,
    /// `Authorization: Basic`, with the credential's user name.
    Basic,
    /// A header of its own, such as `X-Api-Key: SECRET`.
    Header(String),
}

impl HttpAuth {
    /// Parses `bearer`, `basic` or `header=NAME`.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        match raw.trim() {
            "bearer" => Ok(Self::Bearer),
            "basic" => Ok(Self::Basic),
            other => {
                let name = other
                    .strip_prefix("header=")
                    .ok_or(DomainError::new(Field::HttpRequest, Reason::Unknown))?;
                check_name(name)?;
                Ok(Self::Header(name.to_owned()))
            }
        }
    }
}

// A header name: letters, digits and dashes, never a reserved one.
fn check_name(name: &str) -> Result<(), DomainError> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(DomainError::new(Field::HttpRequest, Reason::BadCharacter));
    }
    if RESERVED.contains(&name.to_ascii_lowercase().as_str()) {
        return Err(DomainError::new(Field::HttpRequest, Reason::Unknown));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_stay_on_the_host() {
        assert!(HttpPath::new("/api/v1/items?limit=5").is_ok());
        assert!(HttpPath::new("evil.example/x").is_err());
        assert!(HttpPath::new("/x y").is_err());
        assert!(HttpPath::new("/x\"").is_err());
        assert!(HttpPath::new("/x#frag").is_err());
    }

    #[test]
    fn headers_cannot_carry_a_secret_or_a_destination() {
        assert_eq!(
            HeaderLine::new("Accept:  application/json")
                .unwrap()
                .as_str(),
            "Accept: application/json"
        );
        assert!(HeaderLine::new("Authorization: Bearer x").is_err());
        assert!(HeaderLine::new("host: evil").is_err());
        assert!(HeaderLine::new("X-A: a\nB: b").is_err());
        assert!(HttpAuth::parse("header=Authorization").is_err());
        assert_eq!(
            HttpAuth::parse("header=X-Api-Key").unwrap(),
            HttpAuth::Header("X-Api-Key".to_owned())
        );
        assert_eq!(HttpMethod::parse("post").unwrap(), HttpMethod::Post);
    }
}
