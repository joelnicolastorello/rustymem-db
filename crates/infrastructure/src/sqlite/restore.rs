//! Restores of a migration image: the image is checked and upgraded in a private copy, then its
//! rows are copied into the open database's own tables inside one transaction, so the restored
//! state is published (and sealed) with one commit or not at all.

use std::fs;
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, params_from_iter};
use rustymem_application::{
    AppError, BundleFailure, CredentialRepository, MemoryFilter, MemoryRepository,
    SettingsRepository, TopicRepository,
};
use rustymem_domain::{CredentialName, SecretState};

use super::{MIGRATIONS, SqliteStore, storage};

/// The tables whose rows a restore copies, parents first.
const COPIED: [&str; 6] = [
    "topics",
    "memories",
    "credentials",
    "settings",
    "hook_sessions",
    "secret_uses",
];

/// What a restore empties, children first: the copied tables, remembered approvals and the seal.
const EMPTIED: &str = r"
DELETE FROM approval_grants; DELETE FROM integrity; DELETE FROM secret_uses;
DELETE FROM hook_sessions; DELETE FROM settings; DELETE FROM credentials;
DELETE FROM memories; DELETE FROM topics;";

/// The integrity checks of the full-text indexes against their tables; each fails when an
/// index lost or kept a row it should not (`rank = 1` compares with the content table).
pub(super) const SEARCH_CHECKS: &str = r"
INSERT INTO memory_search (memory_search, rank) VALUES ('integrity-check', 1);
INSERT INTO credential_search (credential_search, rank) VALUES ('integrity-check', 1);";

/// A checked and upgraded copy of an image in a private folder, gone when dropped.
pub(super) struct Staged {
    _dir: tempfile::TempDir,
    store: SqliteStore,
}

impl Staged {
    /// Writes the image to a private folder, refuses anything that is not a sound database of a
    /// supported schema, upgrades it and checks its tables, columns and rows against this build.
    pub(super) fn new(image: &[u8]) -> Result<Self, AppError> {
        let dir = tempfile::tempdir().map_err(|error| AppError::Files {
            detail: error.to_string(),
        })?;
        let source = dir.path().join("image.db");
        fs::write(&source, image).map_err(|error| AppError::Files {
            detail: error.to_string(),
        })?;
        check_image(&source)?;
        let store = SqliteStore::open(&source).map_err(|_| bad())?;
        let staged = Self { _dir: dir, store };
        staged.check_shape()?;
        Ok(staged)
    }

    /// The credentials the image marks as having a stored secret.
    pub(super) fn stored_secrets(&self) -> Result<Vec<CredentialName>, AppError> {
        Ok(CredentialRepository::list(&self.store, None)
            .map_err(|_| bad())?
            .into_iter()
            .filter(|credential| credential.secret == SecretState::Stored)
            .map(|credential| credential.name)
            .collect())
    }

    // The same tables, views, indexes and triggers as a new database, the same columns in each
    // copied table, sound foreign keys, and rows every repository can read back.
    fn check_shape(&self) -> Result<(), AppError> {
        let expected = SqliteStore::open_in_memory()?;
        if self.store.schema_objects()? != expected.schema_objects()? {
            return Err(bad());
        }
        for table in COPIED {
            if self.store.columns(table)? != expected.columns(table)? {
                return Err(bad());
            }
        }
        let broken: i64 = self
            .store
            .connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })
            .map_err(storage)?;
        let readable = self.store.all().is_ok()
            && self.store.summaries(&MemoryFilter::Active).is_ok()
            && self.store.summaries(&MemoryFilter::Archived).is_ok()
            && TopicRepository::list(&self.store).is_ok()
            && CredentialRepository::list(&self.store, None).is_ok()
            && self.store.load().is_ok();
        if broken == 0 && readable {
            Ok(())
        } else {
            Err(bad())
        }
    }
}

impl SqliteStore {
    /// Replaces every row with the staged image's, in the current transaction or one of its
    /// own; the search indexes follow through their triggers and are checked before the end.
    pub(super) fn replace_rows(&self, staged: &Staged) -> Result<(), AppError> {
        self.atomically(|| {
            self.connection.execute_batch(EMPTIED).map_err(storage)?;
            for table in COPIED {
                self.copy_table(&staged.store, table)?;
            }
            self.connection
                .execute("UPDATE secret_uses SET seal = NULL", [])
                .map_err(storage)?;
            self.connection
                .execute_batch(SEARCH_CHECKS)
                .map_err(storage)
        })
    }

    // Copies one table's rows column by column, so the image's own definitions never run here.
    fn copy_table(&self, from: &SqliteStore, table: &str) -> Result<(), AppError> {
        let columns = self.columns(table)?.join(", ");
        let marks = vec!["?"; self.columns(table)?.len()].join(", ");
        let mut read = from
            .connection
            .prepare(&format!("SELECT {columns} FROM {table}"))
            .map_err(storage)?;
        let mut write = self
            .connection
            .prepare(&format!("INSERT INTO {table} ({columns}) VALUES ({marks})"))
            .map_err(storage)?;
        let width = read.column_count();
        let mut rows = read.query([]).map_err(storage)?;
        while let Some(row) = rows.next().map_err(storage)? {
            let values = (0..width)
                .map(|index| row.get::<_, Value>(index))
                .collect::<Result<Vec<_>, _>>()
                .map_err(storage)?;
            write.execute(params_from_iter(values)).map_err(|_| bad())?;
        }
        Ok(())
    }

    // The column names of a table, in order.
    fn columns(&self, table: &str) -> Result<Vec<String>, AppError> {
        let mut statement = self
            .connection
            .prepare("SELECT name FROM pragma_table_info(?1) ORDER BY cid")
            .map_err(storage)?;
        let rows = statement
            .query_map([table], |row| row.get(0))
            .map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }

    // Every schema object of the application, by type and name; the image's definitions never
    // run here, so its columns are what must match.
    fn schema_objects(&self) -> Result<Vec<(String, String)>, AppError> {
        let mut statement = self.connection.prepare(SCHEMA_OBJECTS).map_err(storage)?;
        let rows = statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }
}

/// The schema objects, without SQLite's own.
const SCHEMA_OBJECTS: &str = r"
SELECT type, name FROM sqlite_master WHERE name NOT LIKE 'sqlite_%' ORDER BY type, name";

/// The error for an image that cannot be used.
fn bad() -> AppError {
    AppError::Bundle(BundleFailure::DatabaseImage)
}

/// Opens an image read-only and requires a sound database of a schema this build supports; any
/// other outcome is a bad image, even when the file is not a database at all.
fn check_image(source: &Path) -> Result<(), AppError> {
    let image =
        Connection::open_with_flags(source, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|_| bad())?;
    let verdict: String = image
        .pragma_query_value(None, "integrity_check", |row| row.get(0))
        .map_err(|_| bad())?;
    let version: i64 = image
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(|_| bad())?;
    let supported = 1..=i64::try_from(MIGRATIONS.len()).unwrap_or(0);
    if verdict == "ok" && supported.contains(&version) {
        Ok(())
    } else {
        Err(bad())
    }
}
