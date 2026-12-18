//! Credential reads without secrets, and the log of requests for secrets.

use rustymem_domain::{Credential, CredentialName, ResultLimit, SecretUse, TopicName};

use super::find_existing;
use crate::error::AppError;
use crate::ports::{CredentialRepository, SecretUseLog};

/// Reads credentials; secrets go out only through `RevealSecret`.
pub struct CredentialQueries<'a> {
    credentials: &'a dyn CredentialRepository,
}

impl<'a> CredentialQueries<'a> {
    /// Wires the queries.
    #[must_use]
    pub fn new(credentials: &'a dyn CredentialRepository) -> Self {
        Self { credentials }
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
}

/// Reads the log of requests for secrets.
pub struct SecretLogQuery<'a> {
    log: &'a dyn SecretUseLog,
}

impl<'a> SecretLogQuery<'a> {
    /// Wires the query.
    #[must_use]
    pub fn new(log: &'a dyn SecretUseLog) -> Self {
        Self { log }
    }

    /// The newest entries, newest first; `limit` is 1 to 50.
    pub fn recent(&self, limit: u32) -> Result<Vec<SecretUse>, AppError> {
        self.log.recent(ResultLimit::new(limit)?)
    }
}
