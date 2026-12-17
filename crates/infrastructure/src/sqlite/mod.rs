//! SQLite storage: one file holds memories, topics, credential metadata, settings and sessions.

mod backup;
mod credentials;
mod memories;
mod rows;
mod search;
mod sessions;
mod settings;
mod topics;
mod transaction;

use std::path::Path;

use rusqlite::Connection;
use rustymem_application::AppError;

const MIGRATIONS: [&str; 1] = [include_str!("schema/0001_initial.sql")];
const BUSY_TIMEOUT_MS: i64 = 5_000;

/// The database; it implements every storage port.
pub struct SqliteStore {
    connection: Connection,
}

impl SqliteStore {
    /// Opens or creates the database file, private to the user, and updates its schema.
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            create_private_dir(parent)?;
        }
        let connection = Connection::open(path).map_err(storage)?;
        restrict_file(path)?;
        Self::prepare(connection)
    }

    /// Opens a throwaway database in memory.
    pub fn open_in_memory() -> Result<Self, AppError> {
        Self::prepare(Connection::open_in_memory().map_err(storage)?)
    }

    /// Version of the schema in use.
    pub fn schema_version(&self) -> Result<u32, AppError> {
        let version: i64 = self
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(storage)?;
        u32::try_from(version).map_err(|_| corrupt("user_version"))
    }

    // Sets the connection options and applies pending migrations.
    fn prepare(connection: Connection) -> Result<Self, AppError> {
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(storage)?;
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .map_err(storage)?;
        connection
            .pragma_update(None, "busy_timeout", BUSY_TIMEOUT_MS)
            .map_err(storage)?;
        connection
            .pragma_update(None, "synchronous", "NORMAL")
            .map_err(storage)?;
        let store = Self { connection };
        store.migrate()?;
        Ok(store)
    }

    // Runs each migration newer than the stored version in its own transaction.
    fn migrate(&self) -> Result<(), AppError> {
        let current = usize::try_from(self.schema_version()?).map_err(|_| corrupt("version"))?;
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
            let transaction = self.connection.unchecked_transaction().map_err(storage)?;
            transaction.execute_batch(sql).map_err(storage)?;
            let version = i64::try_from(index + 1).map_err(|_| corrupt("version"))?;
            transaction
                .pragma_update(None, "user_version", version)
                .map_err(storage)?;
            transaction.commit().map_err(storage)?;
        }
        Ok(())
    }
}

/// Converts a database error into the storage error of the application.
#[allow(
    clippy::needless_pass_by_value,
    reason = "used directly as a map_err adapter"
)]
pub(crate) fn storage(error: rusqlite::Error) -> AppError {
    AppError::Storage {
        detail: error.to_string(),
    }
}

/// Error for a stored value that breaks the expected shape.
pub(crate) fn corrupt(what: &str) -> AppError {
    AppError::Storage {
        detail: format!("unexpected stored value: {what}"),
    }
}

/// Whether the error is a unique constraint violation.
pub(crate) fn is_unique_violation(error: &rusqlite::Error) -> bool {
    matches!(
        error,
        rusqlite::Error::SqliteFailure(failure, _)
            if failure.extended_code.get() == rusqlite::ffi::SQLITE_CONSTRAINT_UNIQUE
    )
}

/// Creates the folder of the database, readable only by the user on Unix.
fn create_private_dir(dir: &Path) -> Result<(), AppError> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(dir).map_err(|error| AppError::Files {
        detail: error.to_string(),
    })
}

/// Makes the database file readable only by the user on Unix.
#[cfg_attr(
    not(unix),
    allow(
        clippy::unnecessary_wraps,
        reason = "it can only fail on Unix, where it sets permissions"
    )
)]
fn restrict_file(path: &Path) -> Result<(), AppError> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let permissions = std::fs::Permissions::from_mode(0o600);
        std::fs::set_permissions(path, permissions).map_err(|error| AppError::Files {
            detail: error.to_string(),
        })?;
    }
    #[cfg(not(unix))]
    let _ = path;
    Ok(())
}
