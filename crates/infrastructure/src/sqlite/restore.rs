//! Restores of a migration image: the image is checked and upgraded in a private copy, its rows
//! are copied into a clean database made by this build and checked there through this build's
//! own views, and that clean copy's rows are copied into the open database's tables inside one
//! transaction and checked again, so the restored state is published (and sealed) with one
//! commit or not at all.

use std::io::Write;
use std::path::Path;

use rusqlite::types::Value;
use rusqlite::{Connection, OpenFlags, params_from_iter};
use rustymem_application::{
    AppError, BundleFailure, CredentialRepository, MemoryFilter, MemoryRepository,
    SettingsRepository, TopicRepository,
};
use rustymem_domain::{CredentialName, SecretState, SettingKey};

use super::{MIGRATIONS, SqliteStore, storage};
use crate::private_files::{create_private_file, private_temp_dir};

/// The tables whose rows a restore copies, parents first.
const COPIED: [&str; 6] = [
    "topics",
    "memories",
    "credentials",
    "settings",
    "hook_sessions",
    "secret_uses",
];

/// Settings that belong to the machine, never to an image: its backup folder (a path of the
/// system it came from) and how many backups it keeps.
const LOCAL_SETTINGS: [SettingKey; 2] = [SettingKey::BackupDir, SettingKey::BackupKeep];

/// What a restore empties, children first: the copied tables, remembered approvals and the seal.
/// The namespace, the secret versions and their journal stay: they belong to this database.
const EMPTIED: &str = r"
DELETE FROM approval_grants; DELETE FROM integrity; DELETE FROM secret_uses;
DELETE FROM hook_sessions; DELETE FROM settings; DELETE FROM credentials;
DELETE FROM memories; DELETE FROM topics;";

/// The integrity checks of the full-text indexes against their tables; each fails when an
/// index lost or kept a row it should not (`rank = 1` compares with the content table).
pub(super) const SEARCH_CHECKS: &str = r"
INSERT INTO memory_search (memory_search, rank) VALUES ('integrity-check', 1);
INSERT INTO credential_search (credential_search, rank) VALUES ('integrity-check', 1);
INSERT INTO memory_stems (memory_stems) VALUES ('integrity-check');";

/// A checked copy of an image in a clean database of this build, in a private folder, gone when
/// dropped.
pub(super) struct Staged {
    _dir: tempfile::TempDir,
    store: SqliteStore,
}

impl Staged {
    /// Writes the image to a private folder, refuses anything that is not a sound database of a
    /// supported schema, upgrades it, copies its rows into a clean database made by this build
    /// (the image's own views and triggers never decide what is read) and checks every row
    /// there.
    pub(super) fn new(image: &[u8]) -> Result<Self, AppError> {
        let failed = |error: std::io::Error| AppError::Files {
            detail: error.to_string(),
        };
        let dir = private_temp_dir("rustymem-restore-", None).map_err(failed)?;
        let source = dir.path().join("image.db");
        create_private_file(&source)
            .and_then(|mut file| file.write_all(image))
            .map_err(failed)?;
        check_image(&source)?;
        let upgraded = SqliteStore::open(&source).map_err(|_| bad())?;
        upgraded.check_objects()?;
        let clean = SqliteStore::open(&dir.path().join("clean.db"))?;
        clean.replace_rows(&upgraded).map_err(|_| bad())?;
        clean.check_rows()?;
        Ok(Self {
            _dir: dir,
            store: clean,
        })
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

    /// The clean copy, whose rows a restore takes.
    pub(super) fn rows(&self) -> &SqliteStore {
        &self.store
    }
}

impl SqliteStore {
    /// Replaces every row with those of `from`, in the current transaction or one of its own;
    /// the search indexes follow through their triggers. Before the end the rows are read back
    /// through this build's views and repositories, so nothing unreadable is ever committed.
    pub(super) fn replace_rows(&self, from: &SqliteStore) -> Result<(), AppError> {
        self.atomically(|| {
            self.connection.execute_batch(EMPTIED).map_err(storage)?;
            for table in COPIED {
                self.copy_table(from, table)?;
            }
            self.connection
                .execute("UPDATE secret_uses SET seal = NULL", [])
                .map_err(storage)?;
            // The keychain gets exactly the secrets the image marks; the rows as inserted here
            // must mark the same ones.
            let mut here = stored_names(self)?;
            let mut there = stored_names(from)?;
            here.sort();
            there.sort();
            if here != there {
                return Err(bad());
            }
            self.check_rows()
        })
    }

    // The same tables, views, indexes and triggers as a new database, the same columns in each
    // copied table, and no setting whose name only looks like one.
    fn check_objects(&self) -> Result<(), AppError> {
        let expected = SqliteStore::open_in_memory()?;
        if self.schema_objects()? != expected.schema_objects()? {
            return Err(bad());
        }
        for table in COPIED {
            if self.columns(table)? != expected.columns(table)? {
                return Err(bad());
            }
        }
        let mut keys = self
            .connection
            .prepare("SELECT key FROM settings")
            .map_err(storage)?;
        let keys: Vec<String> = keys
            .query_map([], |row| row.get(0))
            .map_err(storage)?
            .collect::<Result<_, _>>()
            .map_err(storage)?;
        if keys.iter().any(|key| SettingKey::is_variant(key)) {
            return Err(bad());
        }
        Ok(())
    }

    // Sound foreign keys, search indexes that match their tables, and rows every repository can
    // read back through this build's own views.
    fn check_rows(&self) -> Result<(), AppError> {
        let broken: i64 = self
            .connection
            .query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
                row.get(0)
            })
            .map_err(storage)?;
        let readable = self.all().is_ok()
            && self.summaries(&MemoryFilter::Active).is_ok()
            && self.summaries(&MemoryFilter::Archived).is_ok()
            && TopicRepository::list(self).is_ok()
            && CredentialRepository::list(self, None).is_ok()
            && self.load().is_ok()
            && self.check_sessions().is_ok()
            && self.check_secret_uses().is_ok()
            && self.connection.execute_batch(SEARCH_CHECKS).is_ok();
        if broken == 0 && readable {
            Ok(())
        } else {
            Err(bad())
        }
    }

    // Copies one table's rows column by column, so the image's own definitions never run here.
    fn copy_table(&self, from: &SqliteStore, table: &str) -> Result<(), AppError> {
        let columns = self.columns(table)?.join(", ");
        let marks = vec!["?"; self.columns(table)?.len()].join(", ");
        let local = LOCAL_SETTINGS
            .iter()
            .map(|key| format!("'{}'", key.as_str()))
            .collect::<Vec<_>>()
            .join(", ");
        let only = if table == "settings" {
            format!(" WHERE key NOT IN ({local})")
        } else {
            String::new()
        };
        let mut read = from
            .connection
            .prepare(&format!("SELECT {columns} FROM {table}{only}"))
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

/// The credentials a store marks as having a stored secret, by name.
fn stored_names(store: &SqliteStore) -> Result<Vec<String>, AppError> {
    Ok(CredentialRepository::list(store, None)?
        .into_iter()
        .filter(|credential| credential.secret == SecretState::Stored)
        .map(|credential| credential.name.as_str().to_owned())
        .collect())
}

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

#[cfg(test)]
mod tests;
