//! The parts of a `rustymem http` request (decision 0025): the caller picks the method, the path,
//! extra headers and how the secret is sent, never the scheme, the host or the port.

use std::net::Ipv6Addr;

use crate::credential::{Host, Port};
use crate::error::{DomainError, Field, Reason};

const MAX_PATH: usize = 2048;
const MAX_HEADER: usize = 1024;
const MAX_HEADERS: usize = 16;

/// Headers the caller may not set: rustymem sets the secret and the destination itself, and the
/// message framing (length, encoding, connection handling) belongs to the client.
const RESERVED: [&str; 11] = [
    "authorization",
    "proxy-authorization",
    "host",
    "proxy-connection",
    "connection",
    "keep-alive",
    "content-length",
    "transfer-encoding",
    "te",
    "trailer",
    "upgrade",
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

/// The address of a request to a credential's own host, `https://HOST[:PORT]PATH`. The host
/// must be a DNS name or an IP address (IPv6 with or without brackets); a stored URL, user,
/// port, path, query or fragment in the host is refused, so the address the owner approves is
/// exactly the one used.
pub fn https_url(host: &Host, port: Option<Port>, path: &HttpPath) -> Result<String, DomainError> {
    let raw = host.as_str();
    let bare = raw
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(raw);
    let authority = if bare.parse::<Ipv6Addr>().is_ok() {
        format!("[{bare}]")
    } else if is_dns_name(raw) {
        raw.to_owned()
    } else {
        return Err(DomainError::new(Field::Host, Reason::BadCharacter));
    };
    let port = port.map_or_else(String::new, |port| format!(":{}", port.get()));
    Ok(format!("https://{authority}{port}{}", path.as_str()))
}

// A DNS name or an IPv4 address: dot-separated labels of letters, digits, `-` and `_`.
fn is_dns_name(raw: &str) -> bool {
    raw.len() <= 253
        && raw.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
        })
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

    /// The header name, as given.
    #[must_use]
    pub fn name(&self) -> &str {
        self.0.split_once(':').map_or(&self.0, |(name, _)| name)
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

    /// How the secret is sent, for the question to the owner: `bearer`, `basic` or
    /// `header:NAME`; never a value.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Bearer => "bearer".to_owned(),
            Self::Basic => "basic".to_owned(),
            Self::Header(name) => format!("header:{name}"),
        }
    }

    /// Refuses extra headers that repeat the header carrying the secret, whatever the case, so
    /// the server never gets two values for it.
    pub fn check_headers(&self, headers: &[HeaderLine]) -> Result<(), DomainError> {
        let Self::Header(own) = self else {
            return Ok(());
        };
        if headers
            .iter()
            .any(|header| header.name().eq_ignore_ascii_case(own))
        {
            return Err(DomainError::new(Field::HttpRequest, Reason::Duplicate));
        }
        Ok(())
    }
}

// A header name: letters, digits and dashes, never a reserved one.
fn check_name(name: &str) -> Result<(), DomainError> {
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return Err(DomainError::new(Field::HttpRequest, Reason::BadCharacter));
    }
    if RESERVED.contains(&name.to_ascii_lowercase().as_str()) {
        return Err(DomainError::new(Field::HttpRequest, Reason::Duplicate));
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
    fn the_host_of_a_request_is_a_name_or_an_address_never_a_url() {
        let path = HttpPath::new("/v1").unwrap();
        let url = |host: &str, port: Option<u32>| {
            https_url(
                &Host::new(host).unwrap(),
                port.map(|port| Port::new(port).unwrap()),
                &path,
            )
        };
        assert_eq!(
            url("api.lan", Some(8443)).unwrap(),
            "https://api.lan:8443/v1"
        );
        assert_eq!(url("10.0.0.5", None).unwrap(), "https://10.0.0.5/v1");
        assert_eq!(
            url("fe80::1", Some(443)).unwrap(),
            "https://[fe80::1]:443/v1"
        );
        assert_eq!(url("[::1]", None).unwrap(), "https://[::1]/v1");
        for bad in [
            "https://api.lan",
            "user@api.lan",
            "api.lan:8443",
            "api.lan/x",
            "api.lan?x",
            "api.lan#x",
            "-bad.lan",
            "a..b",
        ] {
            assert!(url(bad, None).is_err(), "{bad}");
        }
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

    #[test]
    fn framing_headers_are_reserved_in_any_case() {
        for name in [
            "Content-Length",
            "TRANSFER-ENCODING",
            "Host",
            "Connection",
            "keep-alive",
            "TE",
            "Trailer",
            "Upgrade",
            "Proxy-Authorization",
        ] {
            assert_eq!(
                HeaderLine::new(&format!("{name}: 1")),
                Err(DomainError::new(Field::HttpRequest, Reason::Duplicate)),
                "{name}"
            );
            assert!(
                HttpAuth::parse(&format!("header={name}")).is_err(),
                "{name}"
            );
        }
        assert!(HeaderLine::new("Content-Type: application/json").is_ok());
    }

    #[test]
    fn an_extra_header_cannot_repeat_the_one_that_carries_the_secret() {
        let own = HttpAuth::parse("header=X-Api-Key").unwrap();
        let line = |raw: &str| HeaderLine::new(raw).unwrap();
        assert_eq!(
            own.check_headers(&[line("Accept: a"), line("x-api-key: other")]),
            Err(DomainError::new(Field::HttpRequest, Reason::Duplicate))
        );
        assert_eq!(
            own.check_headers(&[line("X-API-KEY: other")]),
            Err(DomainError::new(Field::HttpRequest, Reason::Duplicate))
        );
        assert!(own.check_headers(&[line("X-Api-Key-2: ok")]).is_ok());
        assert!(
            HttpAuth::Bearer
                .check_headers(&[line("X-Api-Key: a")])
                .is_ok()
        );
    }

    #[test]
    fn the_scheme_is_named_without_any_value() {
        assert_eq!(HttpAuth::Bearer.describe(), "bearer");
        assert_eq!(HttpAuth::Basic.describe(), "basic");
        assert_eq!(
            HttpAuth::parse("header=X-Api-Key").unwrap().describe(),
            "header:X-Api-Key"
        );
        assert_eq!(HeaderLine::new("Accept:  a").unwrap().name(), "Accept");
    }
}
