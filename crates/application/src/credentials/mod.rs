//! Credential use cases.

mod queries;
mod remove;
mod save;

pub use queries::CredentialQueries;
pub use remove::RemoveCredential;
pub use save::{SaveCredential, SaveCredentialInput};

use rustymem_domain::{Credential, CredentialName};

use crate::error::{AppError, Entity};
use crate::ports::CredentialRepository;

/// Loads a credential or fails with `NotFound`.
pub(crate) fn find_existing(
    credentials: &dyn CredentialRepository,
    name: &CredentialName,
) -> Result<Credential, AppError> {
    credentials.find(name)?.ok_or_else(|| AppError::NotFound {
        entity: Entity::Credential,
        name: name.as_str().to_owned(),
    })
}
