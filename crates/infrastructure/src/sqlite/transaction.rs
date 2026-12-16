//! Transactions for use cases that write more than once.

use rustymem_application::{AppError, UnitOfWork};

use super::{SqliteStore, storage};

impl UnitOfWork for SqliteStore {
    // Takes the write lock up front, commits on success and rolls back on failure.
    fn run(&self, operation: &mut dyn FnMut() -> Result<(), AppError>) -> Result<(), AppError> {
        self.connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(storage)?;
        match operation() {
            Ok(()) => self.connection.execute_batch("COMMIT").map_err(storage),
            Err(error) => match self.connection.execute_batch("ROLLBACK") {
                Ok(()) => Err(error),
                Err(rollback) => Err(AppError::Storage {
                    detail: format!("{error}; rollback failed: {rollback}"),
                }),
            },
        }
    }
}
