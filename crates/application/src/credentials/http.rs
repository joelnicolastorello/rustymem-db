//! Use case: send one HTTPS request to a credential's own host with its secret.

use rustymem_domain::{
    Binding, CommandLine, CredentialName, DomainError, Field, HeaderLine, HttpAuth, HttpMethod,
    HttpPath, Reason, https_url,
};

use super::{RevealSecret, SecretGate, find_existing};
use crate::error::{AppError, Refusal};
use crate::ports::{CredentialRepository, HttpClient, SecretReader};
use crate::views::HttpRequest;

/// What `rustymem http` receives.
#[derive(Debug, Clone, Default)]
pub struct HttpInput {
    pub name: String,
    pub method: String,
    pub path: String,
    pub headers: Vec<String>,
    pub auth: String,
    pub body: Option<Vec<u8>>,
    /// Refuse a credential that is not bound (the caller is a sandboxed assistant).
    pub only_bound: bool,
}

/// Calls the stored host only, over HTTPS; the caller picks the method, path and headers, never
/// the scheme, the host, the port or where the secret goes.
pub struct HttpWithSecret<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretReader,
    client: &'a dyn HttpClient,
    gate: &'a SecretGate<'a>,
}

impl<'a> HttpWithSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretReader,
        client: &'a dyn HttpClient,
        gate: &'a SecretGate<'a>,
    ) -> Self {
        Self {
            credentials,
            secrets,
            client,
            gate,
        }
    }

    /// Sends the request and returns the client's exit code.
    pub fn execute(&self, input: &HttpInput) -> Result<u8, AppError> {
        let method = HttpMethod::parse(&input.method)?;
        let path = HttpPath::new(&input.path)?;
        let headers = HeaderLine::all(&input.headers)?;
        let auth = HttpAuth::parse(&input.auth)?;
        auth.check_headers(&headers)?;
        let credential = find_existing(self.credentials, &CredentialName::new(&input.name)?)?;
        if input.only_bound && credential.binding != Binding::Bound {
            return Err(AppError::NotApproved(Refusal::Unbound));
        }
        let Some(host) = credential.host.clone() else {
            return Err(DomainError::new(Field::Host, Reason::Empty).into());
        };
        if auth == HttpAuth::Basic && credential.username.is_none() {
            return Err(DomainError::new(Field::Username, Reason::Empty).into());
        }
        let url = https_url(&host, credential.port, &path)?;
        let label = approval_label(method, &auth, &headers, input.body.as_deref(), &url);
        let request = HttpRequest {
            url,
            method,
            headers,
            auth,
            username: credential.username.clone(),
            body: input.body.clone(),
        };
        let secret = RevealSecret::new(self.credentials, self.secrets, self.gate)
            .for_http(&credential, label)?;
        self.client.send(&request, &secret)
    }
}

/// What the owner is asked about: the method, how the secret is sent (never its value), the
/// size of the body, the address and the names of the extra headers.
fn approval_label(
    method: HttpMethod,
    auth: &HttpAuth,
    headers: &[HeaderLine],
    body: Option<&[u8]>,
    url: &str,
) -> CommandLine {
    let mut parts = vec![
        method.as_str().to_owned(),
        format!("auth={}", auth.describe()),
    ];
    if let Some(body) = body {
        parts.push(format!("body={}B", body.len()));
    }
    parts.push(url.to_owned());
    if !headers.is_empty() {
        let names: Vec<&str> = headers.iter().map(HeaderLine::name).collect();
        parts.push(format!("headers={}", names.join(",")));
    }
    CommandLine::from_parts(parts.iter().map(String::as_str))
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;
    use crate::credentials::fakes::Shelf;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::ports::Approver;
    use crate::views::Approval;
    use rustymem_domain::SecretRequest;

    /// An approver that says no and keeps the question it was shown.
    struct Asker(RefCell<Vec<String>>);

    impl Approver for Asker {
        fn ask(&self, request: &SecretRequest, _: u32) -> Approval {
            let command = request.command.as_ref().map(CommandLine::as_str);
            self.0.borrow_mut().push(command.unwrap_or("?").to_owned());
            Approval::Denied
        }
    }

    /// A client that records what it was asked to send.
    struct Recorder(RefCell<Vec<HttpRequest>>);

    impl HttpClient for Recorder {
        fn send(
            &self,
            request: &HttpRequest,
            _: &rustymem_domain::SecretValue,
        ) -> Result<u8, AppError> {
            self.0.borrow_mut().push(request.clone());
            Ok(0)
        }
    }

    fn input(auth: &str, headers: &[&str], body: Option<&[u8]>) -> HttpInput {
        HttpInput {
            name: "box".to_owned(),
            method: "post".to_owned(),
            path: "/v1/items".to_owned(),
            headers: headers.iter().map(|line| (*line).to_owned()).collect(),
            auth: auth.to_owned(),
            body: body.map(<[u8]>::to_vec),
            only_bound: false,
        }
    }

    // The question the owner would see for a request.
    fn question(input: &HttpInput) -> String {
        let shelf = Shelf::with_host(Some("api.lan"));
        let world = GateWorld::confirming(Approval::Denied);
        let asker = Asker(RefCell::new(Vec::new()));
        let gate = SecretGate::new(&world, &asker, &world, &world);
        let client = Recorder(RefCell::new(Vec::new()));
        let denied = HttpWithSecret::new(&shelf, &shelf, &client, &gate).execute(input);
        assert!(denied.is_err() && client.0.borrow().is_empty());
        asker.0.borrow()[0].clone()
    }

    #[test]
    fn the_question_says_how_the_credential_is_sent_without_any_value() {
        let url = "https://api.lan:2222/v1/items";
        assert_eq!(
            question(&input("bearer", &[], None)),
            format!("POST auth=bearer {url}")
        );
        assert_eq!(
            question(&input(
                "basic",
                &["Accept: a/b", "X-Trace: t0ken"],
                Some(b"12345")
            )),
            format!("POST auth=basic body=5B {url} headers=Accept,X-Trace")
        );
        let own = question(&input("header=X-Api-Key", &[], Some(b"")));
        assert_eq!(own, format!("POST auth=header:X-Api-Key body=0B {url}"));
        let shown = question(&input("bearer", &["X-Trace: t0ken"], Some(b"s3cr3t body")));
        assert!(!shown.contains("t0ken") && !shown.contains("s3cr3t") && !shown.contains("p4ss"));
        assert_ne!(
            question(&input("bearer", &[], None)),
            question(&input("header=X-Api-Key", &[], None)),
            "two ways of sending are two questions"
        );
    }

    #[test]
    fn a_header_that_repeats_the_secret_header_or_frames_the_message_is_refused() {
        let shelf = Shelf::with_host(Some("api.lan"));
        let world = GateWorld::confirming(Approval::Granted);
        let asker = Asker(RefCell::new(Vec::new()));
        let gate = SecretGate::new(&world, &asker, &world, &world);
        let client = Recorder(RefCell::new(Vec::new()));
        let run =
            |input: &HttpInput| HttpWithSecret::new(&shelf, &shelf, &client, &gate).execute(input);
        for bad in [
            input("header=X-Api-Key", &["x-api-key: other"], None),
            input("header=X-Api-Key", &["X-API-KEY: other"], None),
            input("bearer", &["Content-Length: 0"], None),
            input("bearer", &["transfer-encoding: chunked"], None),
            input("bearer", &["Host: other.example"], None),
            input("bearer", &["Connection: close"], None),
        ] {
            assert!(matches!(run(&bad), Err(AppError::Invalid(_))));
        }
        assert!(client.0.borrow().is_empty(), "nothing was sent");
        assert!(asker.0.borrow().is_empty(), "nobody was asked");
        assert_eq!(world.log.borrow().len(), 0, "nothing was logged");
    }
}
