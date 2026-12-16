//! Credential reads, including the explicit reveal of a secret.

use rustymem_domain::{Credential, CredentialName, SecretValue, TopicName};

use super::find_existing;
use crate::error::{AppError, Entity};
use crate::ports::{CredentialRepository, SecretVault};

/// Reads credentials and, on request, their secrets.
pub struct CredentialQueries<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
}

impl<'a> CredentialQueries<'a> {
    /// Wires the queries.
    #[must_use]
    pub fn new(credentials: &'a dyn CredentialRepository, secrets: &'a dyn SecretVault) -> Self {
        Self {
            credentials,
            secrets,
        }
    }

    /// One credential without its secret.
    pub fn show(&self, name: &str) -> Result<Credential, AppError> {
        find_existing(self.credentials, &CredentialName::new(name)?)
    }

    /// Credentials, optionally of one topic.
    pub fn list(&self, topic: Option<&str>) -> Result<Vec<Credential>, AppError> {
        let topic = topic.map(TopicName::new).transpose()?;
        self.credentials.list(topic.as_ref())
    }

    /// Whether the system keychain answers.
    pub fn keychain_status(&self) -> Result<(), AppError> {
        self.secrets.check()
    }

    /// The secret of a credential, read from the keychain.
    pub fn reveal(&self, name: &str) -> Result<SecretValue, AppError> {
        let credential = self.show(name)?;
        self.secrets
            .read(&credential.name)?
            .ok_or_else(|| AppError::NotFound {
                entity: Entity::Secret,
                name: credential.name.as_str().to_owned(),
            })
    }
}
