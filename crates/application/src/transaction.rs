//! Runs one use case step inside a transaction and hands back what it produced.

use crate::error::AppError;
use crate::ports::UnitOfWork;

/// Runs the operation in one transaction: reads and writes see the same state.
pub(crate) fn in_transaction<T>(
    work: &dyn UnitOfWork,
    mut operation: impl FnMut() -> Result<T, AppError>,
) -> Result<T, AppError> {
    let mut produced = None;
    work.run(&mut || {
        produced = Some(operation()?);
        Ok(())
    })?;
    produced.ok_or_else(|| AppError::Storage {
        detail: "the transaction ended without running its operation".to_owned(),
    })
}
