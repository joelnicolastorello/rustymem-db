//! `rustymem http`: one HTTPS request through the system curl, configured only on its standard
//! input, so the secret is in no argument, variable or file.

use std::ffi::OsStr;
use std::io::Write;
use std::process::Command;

use rustymem_application::{AppError, HttpClient, HttpRequest};
use rustymem_domain::{HttpAuth, HttpMethod, SecretValue};
use tempfile::NamedTempFile;
use zeroize::Zeroizing;

use super::{ChildPrograms, KEPT, SYSTEM_PATH, run_masked};

/// The system curl; the caller's `PATH` is never used.
#[cfg(not(windows))]
const CURL: &str = "/usr/bin/curl";
#[cfg(windows)]
const CURL: &str = r"C:\Windows\System32\curl.exe";

/// `-q` (first) skips every curlrc; the URL is taken as written (no `[1-9]` or `{a,b}` ranges,
/// so one approval is one request); only HTTPS, no redirect, a time limit, errors shown, and an
/// HTTP error status ends with exit code 22 after printing the body.
const ARGUMENTS: [&str; 14] = [
    "-q",
    "--globoff",
    "--config",
    "-",
    "--proto",
    "=https",
    "--max-redirs",
    "0",
    "--max-time",
    "120",
    "--silent",
    "--show-error",
    "--no-progress-meter",
    "--fail-with-body",
];

impl HttpClient for ChildPrograms {
    fn send(&self, request: &HttpRequest, secret: &SecretValue) -> Result<u8, AppError> {
        let failed = |error: std::io::Error| AppError::Program {
            program: "curl".to_owned(),
            detail: error.to_string(),
        };
        if secret.expose().contains(['\n', '\r']) {
            return Err(AppError::Program {
                program: "curl".to_owned(),
                detail: "a secret of more than one line cannot go in a header".to_owned(),
            });
        }
        let body = match &request.body {
            Some(bytes) => {
                let mut file = NamedTempFile::with_prefix("rustymem-http-").map_err(failed)?;
                file.write_all(bytes).map_err(failed)?;
                Some(file)
            }
            None => None,
        };
        let config = configuration(request, secret, body.as_ref().map(NamedTempFile::path));
        let mut child = Command::new(CURL);
        child.env_clear().env("PATH", SYSTEM_PATH);
        for name in KEPT {
            if let Some(value) = std::env::var_os(name) {
                child.env(name, value);
            }
        }
        child.args(ARGUMENTS);
        run_masked(child, OsStr::new(CURL), Some(&config), secret)
    }
}

/// The curl configuration: the URL, method, headers, the secret where asked, and the body file.
fn configuration(
    request: &HttpRequest,
    secret: &SecretValue,
    body: Option<&std::path::Path>,
) -> Zeroizing<String> {
    let mut lines = vec![format!("url = \"{}\"", quoted(&request.url))];
    if request.method == HttpMethod::Head {
        lines.push("head".to_owned());
    } else {
        lines.push(format!("request = \"{}\"", request.method.as_str()));
    }
    for header in &request.headers {
        lines.push(format!("header = \"{}\"", quoted(header.as_str())));
    }
    let key = secret.expose();
    let user = request
        .username
        .as_ref()
        .map_or("", rustymem_domain::Username::as_str);
    lines.push(match &request.auth {
        HttpAuth::Bearer => format!("header = \"Authorization: Bearer {}\"", quoted(key)),
        HttpAuth::Basic => format!("user = \"{}:{}\"", quoted(user), quoted(key)),
        HttpAuth::Header(name) => format!("header = \"{name}: {}\"", quoted(key)),
    });
    if let Some(path) = body {
        lines.push(format!(
            "data-binary = \"@{}\"",
            quoted(&path.to_string_lossy())
        ));
    }
    let mut text = Zeroizing::new(lines.join("\n"));
    text.push('\n');
    text
}

/// A value inside curl's double quotes.
fn quoted(value: &str) -> String {
    value.replace('\\', "\\\\").replace('"', "\\\"")
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{HeaderLine, Username};

    use super::*;

    fn request(auth: HttpAuth) -> HttpRequest {
        HttpRequest {
            url: "https://api.lan:8443/v1/items?x=1".to_owned(),
            method: HttpMethod::Post,
            headers: vec![HeaderLine::new("Accept: application/json").unwrap()],
            auth,
            username: Some(Username::new("admin").unwrap()),
            body: None,
        }
    }

    #[test]
    fn the_secret_goes_only_where_the_scheme_says() {
        let secret = SecretValue::new("t\"k\\n").unwrap();
        let bearer = configuration(&request(HttpAuth::Bearer), &secret, None);
        assert_eq!(
            bearer.as_str(),
            "url = \"https://api.lan:8443/v1/items?x=1\"\nrequest = \"POST\"\nheader = \"Accept: application/json\"\nheader = \"Authorization: Bearer t\\\"k\\\\n\"\n"
        );
        let basic = configuration(&request(HttpAuth::Basic), &secret, None);
        assert!(basic.contains("user = \"admin:t\\\"k\\\\n\""));
        let own = configuration(
            &request(HttpAuth::Header("X-Api-Key".to_owned())),
            &secret,
            Some(std::path::Path::new("/tmp/b")),
        );
        assert!(own.contains("header = \"X-Api-Key: t\\\"k\\\\n\""));
        assert!(own.ends_with("data-binary = \"@/tmp/b\"\n"));
    }

    #[test]
    fn curl_reads_no_configuration_of_its_own() {
        assert_eq!(ARGUMENTS[0], "-q");
        assert!(ARGUMENTS.contains(&"=https"));
        // `[1-2]` in an approved path never turns into two requests.
        assert!(ARGUMENTS.contains(&"--globoff"));
    }
}
