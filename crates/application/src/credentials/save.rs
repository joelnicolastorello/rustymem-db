//! Use case: save a credential and, when given, its secret.

use rustymem_domain::{
    Binding, Credential, CredentialKind, CredentialName, Description, Host, Port, SecretState,
    SecretValue, Timestamp, TopicName, Username,
};

use crate::error::{AppError, Refusal};
use crate::ports::{Clock, CredentialRepository, SecretVault, TopicRepository, UnitOfWork};
use crate::transaction::in_transaction;

const DEFAULT_TOPIC: &str = "credentials";

/// A credential as received from the edge; `None` keeps the stored value.
#[derive(Debug, Clone, Default)]
pub struct SaveCredentialInput {
    pub name: String,
    pub topic: Option<String>,
    pub kind: Option<String>,
    pub host: Option<String>,
    pub port: Option<u32>,
    pub username: Option<String>,
    pub note: Option<String>,
    pub secret: Option<String>,
    /// Bind the secret to the stored destination (only `rustymem ssh` may use it).
    pub bound: bool,
}

/// Creates or updates a credential; the secret goes to the keychain, never to the database.
pub struct SaveCredential<'a> {
    credentials: &'a dyn CredentialRepository,
    topics: &'a dyn TopicRepository,
    secrets: &'a dyn SecretVault,
    work: &'a dyn UnitOfWork,
    clock: &'a dyn Clock,
}

impl<'a> SaveCredential<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        topics: &'a dyn TopicRepository,
        secrets: &'a dyn SecretVault,
        work: &'a dyn UnitOfWork,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            credentials,
            topics,
            secrets,
            work,
            clock,
        }
    }

    /// Merges the input into the stored credential and saves it in one transaction; the secret
    /// goes to the keychain last, so a keychain failure leaves the database unchanged.
    pub fn execute(&self, input: &SaveCredentialInput) -> Result<Credential, AppError> {
        let name = CredentialName::new(&input.name)?;
        let secret = input.secret.as_deref().map(SecretValue::new).transpose()?;
        let now = self.clock.now();
        in_transaction(self.work, || {
            let mut credential = match self.credentials.find(&name)? {
                Some(existing) => existing,
                None => blank(name.clone(), now)?,
            };
            let before = credential.clone();
            merge(&mut credential, input)?;
            if before.binding == Binding::Bound && !before.same_destination(&credential) {
                return Err(AppError::NotApproved(Refusal::Bound));
            }
            if input.bound {
                credential.bind()?;
            }
            if secret.is_some() {
                credential.secret = SecretState::Stored;
            }
            credential.updated = now;
            self.topics.ensure(&credential.topic, now)?;
            self.credentials.upsert(&credential)?;
            if let Some(secret) = &secret {
                self.secrets.store(&credential.name, secret)?;
            }
            Ok(credential)
        })
    }
}

/// A new credential with no data yet.
fn blank(name: CredentialName, now: Timestamp) -> Result<Credential, AppError> {
    Ok(Credential {
        name,
        topic: TopicName::new(DEFAULT_TOPIC)?,
        kind: CredentialKind::Other,
        host: None,
        port: None,
        username: None,
        note: None,
        secret: SecretState::Absent,
        binding: Binding::Open,
        host_keys: None,
        created: now,
        updated: now,
    })
}

/// Copies every given field, validated, onto the credential.
fn merge(credential: &mut Credential, input: &SaveCredentialInput) -> Result<(), AppError> {
    if let Some(topic) = &input.topic {
        credential.topic = TopicName::new(topic)?;
    }
    if let Some(kind) = &input.kind {
        credential.kind = CredentialKind::parse(kind)?;
    }
    if let Some(host) = &input.host {
        credential.host = Some(Host::new(host)?);
    }
    if let Some(port) = input.port {
        credential.port = Some(Port::new(port)?);
    }
    if let Some(username) = &input.username {
        credential.username = Some(Username::new(username)?);
    }
    if let Some(note) = &input.note {
        credential.note = Some(Description::new(note)?);
    }
    Ok(())
}
