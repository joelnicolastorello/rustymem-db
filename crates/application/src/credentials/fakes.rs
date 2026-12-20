//! One credential in memory, with its secret and an ssh connector that records its calls.

use std::cell::{Cell, RefCell};
use std::ffi::OsString;

use rustymem_domain::{
    Binding, Credential, CredentialKind, CredentialName, Description, Host, Port, SecretState,
    SecretValue, Timestamp, TopicName, Username,
};

use crate::error::AppError;
use crate::ports::{CredentialRepository, SecretVault, SshConnector, UnitOfWork};
use crate::views::SshTarget;

/// The credential `box` (`root` at port 2222, secret `p4ss`) and what the connector ran:
/// host, number of command words and the secret it got.
pub(crate) struct Shelf {
    credential: RefCell<Credential>,
    pub ran: RefCell<Vec<(String, usize, String)>>,
    /// Another command changes the note when the next transaction begins.
    pub raced: Cell<bool>,
}

impl Shelf {
    /// An open credential with the given host.
    pub(crate) fn with_host(host: Option<&str>) -> Self {
        let credential = Credential {
            name: CredentialName::new("box").unwrap(),
            topic: TopicName::new("work").unwrap(),
            kind: CredentialKind::Ssh,
            host: host.map(|text| Host::new(text).unwrap()),
            port: Some(Port::new(2222).unwrap()),
            username: Some(Username::new("root").unwrap()),
            note: None,
            secret: SecretState::Stored,
            binding: Binding::Open,
            host_keys: None,
            created: Timestamp::from_unix_seconds(1),
            updated: Timestamp::from_unix_seconds(1),
        };
        Self {
            credential: RefCell::new(credential),
            ran: RefCell::new(Vec::new()),
            raced: Cell::new(false),
        }
    }

    /// A credential bound to `10.0.0.5`.
    pub(crate) fn bound() -> Self {
        let shelf = Self::with_host(Some("10.0.0.5"));
        shelf.credential.borrow_mut().binding = Binding::Bound;
        shelf
    }

    /// Marks the credential as having no secret.
    pub(crate) fn forget_secret(&self) {
        self.credential.borrow_mut().secret = SecretState::Absent;
    }

    /// The credential as stored now.
    pub(crate) fn stored(&self) -> Credential {
        self.credential.borrow().clone()
    }
}

impl CredentialRepository for Shelf {
    fn find(&self, name: &CredentialName) -> Result<Option<Credential>, AppError> {
        let credential = self.credential.borrow();
        Ok((credential.name == *name).then(|| credential.clone()))
    }
    fn upsert(&self, credential: &Credential) -> Result<(), AppError> {
        *self.credential.borrow_mut() = credential.clone();
        Ok(())
    }
    fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
        Ok(())
    }
    fn list(&self, _: Option<&TopicName>) -> Result<Vec<Credential>, AppError> {
        Ok(vec![self.stored()])
    }
}

impl SecretVault for Shelf {
    fn store(&self, _: &CredentialName, _: &SecretValue) -> Result<(), AppError> {
        Ok(())
    }
    fn read(&self, _: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        Ok(Some(SecretValue::new("p4ss").unwrap()))
    }
    fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
        Ok(())
    }
}

impl UnitOfWork for Shelf {
    fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
        if self.raced.replace(false) {
            self.credential.borrow_mut().note = Some(Description::new("changed").unwrap());
        }
        operation()
    }
}

impl SshConnector for Shelf {
    fn run(
        &self,
        target: &SshTarget,
        command: &[OsString],
        secret: &SecretValue,
    ) -> Result<u8, AppError> {
        self.ran.borrow_mut().push((
            target.host.as_str().to_owned(),
            command.len(),
            secret.expose().to_owned(),
        ));
        Ok(3)
    }
}
