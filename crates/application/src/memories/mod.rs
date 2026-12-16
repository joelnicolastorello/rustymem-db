//! Memory use cases.

mod add;
mod append;
mod edit;
mod queries;
mod status;

pub use add::{AddMemory, AddMemoryInput};
pub use append::AppendMemory;
pub use edit::{EditMemory, EditMemoryInput};
pub use queries::{ListInput, MemoryQueries};
pub use status::{ChangeMemoryStatus, StatusChange};

use rustymem_domain::{Memory, MemoryName};

use crate::error::{AppError, Entity};
use crate::ports::MemoryRepository;

/// Loads a memory or fails with `NotFound`.
pub(crate) fn find_existing(
    memories: &dyn MemoryRepository,
    name: &MemoryName,
) -> Result<Memory, AppError> {
    memories.find(name)?.ok_or_else(|| AppError::NotFound {
        entity: Entity::Memory,
        name: name.as_str().to_owned(),
    })
}
