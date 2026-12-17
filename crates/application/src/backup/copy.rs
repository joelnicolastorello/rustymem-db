//! Use case: write a consistent copy of the database to a new file.

use std::path::Path;

use crate::error::AppError;
use crate::ports::DatabaseBackup;

/// Copies the database on request.
pub struct BackupDatabase<'a> {
    database: &'a dyn DatabaseBackup,
}

impl<'a> BackupDatabase<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(database: &'a dyn DatabaseBackup) -> Self {
        Self { database }
    }

    /// Writes the copy; an existing file is never overwritten.
    pub fn execute(&self, file: &Path) -> Result<(), AppError> {
        self.database.copy_to(file)
    }
}
