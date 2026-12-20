//! Use case: send one HTTPS request to a credential's own host with its secret.

use rustymem_domain::{
    Binding, CommandLine, CredentialName, DomainError, Field, HeaderLine, HttpAuth, HttpMethod,
    HttpPath, Reason,
};

use super::{RevealSecret, SecretGate, find_existing};
use crate::error::{AppError, Refusal};
use crate::ports::{CredentialRepository, HttpClient, SecretVault};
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
    secrets: &'a dyn SecretVault,
    client: &'a dyn HttpClient,
    gate: &'a SecretGate<'a>,
}

impl<'a> HttpWithSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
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
        let port = credential
            .port
            .map_or_else(String::new, |port| format!(":{}", port.get()));
        let url = format!("https://{}{port}{}", host.as_str(), path.as_str());
        let label = CommandLine::from_parts([method.as_str(), url.as_str()]);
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
