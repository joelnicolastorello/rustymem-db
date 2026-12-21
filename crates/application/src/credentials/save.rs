//! Use case: save a credential and, when given, its secret.

use rustymem_domain::{
    Binding, CommandLine, Credential, CredentialKind, CredentialName, Description, Host, Port,
    SecretAction, SecretRequest, SecretState, SecretValue, Timestamp, TopicName, Username,
};

use super::SecretGate;

use crate::error::{AppError, Refusal};
use crate::ports::{Clock, CredentialRepository, CredentialSecrets, TopicRepository, UnitOfWork};
use crate::transaction::in_transaction;
use crate::vault::{StagedSecret, conclude};

const DEFAULT_TOPIC: &str = "credentials";

/// A credential as received from the edge; `None` keeps the stored value. No `Debug`: the
/// secret is a plain string here.
#[derive(Clone, Default)]
pub struct SaveCredentialInput {
    pub name: String,
    pub topic: Option<String>,
    pub kind: Option<String>,
    pub host: Option<String>,
    pub port: Option<u32>,
    pub username: Option<String>,
    pub note: Option<String>,
    pub secret: Option<String>,
    /// Bind the secret to the stored destination (only `rustymem ssh` and `rustymem http` may use it).
    pub bound: bool,
    /// The change comes from a sandboxed assistant through `rustymem agent`: changing the
    /// destination, binding or secret of a credential that has a secret needs the owner.
    pub from_agent: bool,
}

/// Who asked for the save, and for an assistant, the credential as it was when the decision
/// whether to ask the owner was made (`None`: there was none).
enum Actor {
    Owner,
    Assistant { observed: Option<Credential> },
}

/// What one save writes: the new secret, already in an entry of its own, and who decided on
/// which state.
struct Plan<'p> {
    staged: Option<&'p StagedSecret>,
    actor: &'p Actor,
}

/// Creates or updates a credential; the secret goes to the keychain, never to the database.
pub struct SaveCredential<'a> {
    credentials: &'a dyn CredentialRepository,
    topics: &'a dyn TopicRepository,
    secrets: &'a dyn CredentialSecrets,
    work: &'a dyn UnitOfWork,
    clock: &'a dyn Clock,
    gate: Option<&'a SecretGate<'a>>,
}

impl<'a> SaveCredential<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        topics: &'a dyn TopicRepository,
        secrets: &'a dyn CredentialSecrets,
        work: &'a dyn UnitOfWork,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            credentials,
            topics,
            secrets,
            work,
            clock,
            gate: None,
        }
    }

    /// Adds the gate that asks the owner about an assistant's change; without it such a change
    /// is refused.
    #[must_use]
    pub fn guarded(mut self, gate: &'a SecretGate<'a>) -> Self {
        self.gate = Some(gate);
        self
    }

    /// Merges the input into the stored credential and saves it in one transaction. A new
    /// secret is written first to a keychain entry of its own, a new version, and becomes current
    /// inside the transaction; the version it replaces is deleted only after the commit. A
    /// failed or cut save therefore never touches the secret in use, nor one another command
    /// stored meanwhile (decision 0029).
    pub fn execute(&self, input: &SaveCredentialInput) -> Result<Credential, AppError> {
        let name = CredentialName::new(&input.name)?;
        let secret = input.secret.as_deref().map(SecretValue::new).transpose()?;
        let actor = self.authorize(&name, input, secret.is_some())?;
        let staged = secret
            .as_ref()
            .map(|secret| self.secrets.stage(&name, secret))
            .transpose()?;
        let plan = Plan {
            staged: staged.as_ref(),
            actor: &actor,
        };
        let saved = self.save(&name, input, &plan);
        conclude(self.secrets, staged.as_slice(), saved)
    }

    // Asks the owner, outside any transaction, when an assistant changes a credential that has
    // a secret. For an assistant the state the decision was made on is kept, absence included,
    // whether the owner was asked or not: the write goes ahead only on that same state.
    fn authorize(
        &self,
        name: &CredentialName,
        input: &SaveCredentialInput,
        new_secret: bool,
    ) -> Result<Actor, AppError> {
        if !input.from_agent {
            return Ok(Actor::Owner);
        }
        let observed = self.credentials.find(name)?;
        if let Some(current) = &observed
            && needs_owner(current, input, new_secret)?
        {
            let gate = self.gate.ok_or(AppError::NotApproved(Refusal::Denied))?;
            gate.admit(SecretRequest {
                action: SecretAction::Manage,
                credential: Some(name.clone()),
                command: Some(change_summary(current, input, new_secret)?),
            })?;
        }
        Ok(Actor::Assistant { observed })
    }

    // The transaction, which makes the staged secret current. For an assistant, a credential created, changed or removed since the decision is a conflict, so
    // a change that looked harmless never lands on a credential that now needs the owner.
    fn save(
        &self,
        name: &CredentialName,
        input: &SaveCredentialInput,
        plan: &Plan<'_>,
    ) -> Result<Credential, AppError> {
        let now = self.clock.now();
        in_transaction(self.work, || {
            let found = self.credentials.find(name)?;
            if let Actor::Assistant { observed } = plan.actor
                && found != *observed
            {
                return Err(AppError::Conflict);
            }
            let mut credential = match found {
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
            if plan.staged.is_some() {
                credential.secret = SecretState::Stored;
            }
            credential.updated = now;
            self.topics.ensure(&credential.topic, now)?;
            self.credentials.upsert(&credential)?;
            if let Some(staged) = plan.staged {
                // The secret this database had goes after the commit, wherever it is kept.
                if before.secret == SecretState::Stored {
                    self.secrets.retire(&credential.name)?;
                }
                self.secrets.adopt(staged)?;
            }
            Ok(credential)
        })
    }
}

/// Whether an assistant's change of a credential that has a secret touches what decides where
/// the secret goes: a new secret, a binding, or another host, port, user or kind.
fn needs_owner(
    current: &Credential,
    input: &SaveCredentialInput,
    new_secret: bool,
) -> Result<bool, AppError> {
    if current.secret != SecretState::Stored {
        return Ok(false);
    }
    let mut after = current.clone();
    merge(&mut after, input)?;
    Ok(new_secret
        || (input.bound && current.binding == Binding::Open)
        || !current.same_destination(&after))
}

/// What an assistant's change does to a credential, for the owner's question and the log:
/// each destination field that changes (old and new value), a new secret, a new binding.
fn change_summary(
    current: &Credential,
    input: &SaveCredentialInput,
    new_secret: bool,
) -> Result<CommandLine, AppError> {
    let mut after = current.clone();
    merge(&mut after, input)?;
    let shown = |value: Option<String>| value.unwrap_or_else(|| "none".to_owned());
    let mut parts = Vec::new();
    let fields = [
        (
            "kind",
            Some(current.kind.as_str().to_owned()),
            Some(after.kind.as_str().to_owned()),
        ),
        (
            "host",
            current.host.as_ref().map(|host| host.as_str().to_owned()),
            after.host.as_ref().map(|host| host.as_str().to_owned()),
        ),
        (
            "port",
            current.port.map(|port| port.get().to_string()),
            after.port.map(|port| port.get().to_string()),
        ),
        (
            "user",
            current
                .username
                .as_ref()
                .map(|user| user.as_str().to_owned()),
            after.username.as_ref().map(|user| user.as_str().to_owned()),
        ),
    ];
    for (field, before, now) in fields {
        if before != now {
            parts.push(format!("{field} {} to {};", shown(before), shown(now)));
        }
    }
    if new_secret {
        parts.push("a new secret;".to_owned());
    }
    if input.bound && current.binding == Binding::Open {
        parts.push("bind it to its host;".to_owned());
    }
    Ok(CommandLine::from_text(&parts.join(" ")))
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
