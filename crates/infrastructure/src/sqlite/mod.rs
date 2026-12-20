//! SQLite storage: one file holds memories, topics, credential metadata, settings, sessions and
//! the log of requests for secrets.

mod backup;
mod credentials;
mod memories;
mod restore;
mod rows;
mod seal;
mod search;
mod secret_uses;
mod sessions;
mod settings;
mod topics;
mod transaction;

pub(crate) use seal::use_text;

use std::path::Path;

use rusqlite::Connection;
use rustymem_application::AppError;

const MIGRATIONS: [&str; 8] = [
    include_str!("schema/0001_initial.sql"),
    include_str!("schema/0002_read_counts.sql"),
    include_str!("schema/0003_secret_uses.sql"),
    include_str!("schema/0004_keep_reveal_confirm.sql"),
    include_str!("schema/0005_bound_credentials.sql"),
    include_str!("schema/0006_handover_log.sql"),
    include_str!("schema/0007_sealed_security.sql"),
    include_str!("schema/0008_grants_follow_credentials.sql"),
];
/// Versions whose migration only keeps what a database made by an older version did: a new
/// database takes the version without running it.
const UPGRADE_ONLY: [usize; 1] = [4];
const BUSY_TIMEOUT_MS: i64 = 5_000;

/// The database; it implements every storage port.
pub struct SqliteStore {
    pub(crate) connection: Connection,
}

impl SqliteStore {
    /// Opens or creates the database file, private to the user, and updates its schema.
    pub fn open(path: &Path) -> Result<Self, AppError> {
        if let Some(parent) = path.parent() {
            create_private_dir(parent)?;
        }
        let connection = Connection::open(path).map_err(storage)?;
        // A newer schema is refused before its file mode or journal mode is touched.
        let store = Self { connection };
        store.checked_version()?;
        restrict_file(path)?;
        Self::prepare(store.connection)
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

    // Brings the schema up to date in one transaction that holds the write lock from the start:
    // the version is read again under the lock, so two openings never migrate from the same
    // state, and a creation cut short leaves version 0 and starts over as a new database (never
    // as an old one, whose upgrade-only migrations would run). A version newer than this build
    // knows is refused before anything is written.
    fn migrate(&self) -> Result<(), AppError> {
        if self.checked_version()? == MIGRATIONS.len() {
            return Ok(());
        }
        self.connection
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(storage)?;
        let done = self
            .apply_migrations()
            .and_then(|()| self.connection.execute_batch("COMMIT").map_err(storage));
        if done.is_err() && !self.connection.is_autocommit() {
            self.connection.execute_batch("ROLLBACK").ok();
        }
        done
    }

    // Runs every migration newer than the stored version; a new database (version 0) skips the
    // upgrade-only ones.
    fn apply_migrations(&self) -> Result<(), AppError> {
        let current = self.checked_version()?;
        for (index, sql) in MIGRATIONS.iter().enumerate().skip(current) {
            if current > 0 || !UPGRADE_ONLY.contains(&(index + 1)) {
                self.connection.execute_batch(sql).map_err(storage)?;
            }
        }
        let latest = i64::try_from(MIGRATIONS.len()).map_err(|_| corrupt("version"))?;
        self.connection
            .pragma_update(None, "user_version", latest)
            .map_err(storage)
    }

    // The stored version, refused when it is newer than this build knows.
    fn checked_version(&self) -> Result<usize, AppError> {
        let current = usize::try_from(self.schema_version()?).map_err(|_| corrupt("version"))?;
        if current > MIGRATIONS.len() {
            return Err(AppError::Storage {
                detail: format!(
                    "schema {current} was made by a newer rustymem; this build knows up to {}",
                    MIGRATIONS.len()
                ),
            });
        }
        Ok(current)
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

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use rustymem_application::MemoryRepository;
    use rustymem_domain::MemoryName;

    use super::*;

    #[test]
    fn a_database_of_the_first_schema_upgrades_in_place() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(MIGRATIONS[0]).unwrap();
        old.execute_batch(
            "INSERT INTO topics (name, created_at, updated_at) VALUES ('work', 5, 5);
             INSERT INTO memories (name, topic_id, kind, description, body, created_at, updated_at)
             VALUES ('old-note', 1, 'reference', 'Kept', 'Body words', 5, 6);
             PRAGMA user_version = 1;",
        )
        .unwrap();
        drop(old);
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), 8);
        assert_eq!(reveal_confirm(&store), Some("off".to_owned()));
        let name = MemoryName::new("old-note").unwrap();
        assert_eq!(
            store.find(&name).unwrap().unwrap().body.as_str(),
            "Body words"
        );
        let (count, last): (i64, Option<i64>) = store
            .connection
            .query_row(
                "SELECT read_count, last_read_at FROM memories WHERE name = 'old-note'",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!((count, last), (0, None));
        let hits: i64 = store
            .connection
            .query_row(
                "SELECT count(*) FROM memory_search WHERE memory_search MATCH 'words'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
    }

    /// The stored `reveal-confirm` row, if any.
    fn reveal_confirm(store: &SqliteStore) -> Option<String> {
        store
            .connection
            .query_row(
                "SELECT value FROM settings WHERE key = 'reveal-confirm'",
                [],
                |row| row.get(0),
            )
            .ok()
    }

    #[test]
    fn a_new_database_asks_before_secrets_and_an_old_one_keeps_its_choice() {
        use rustymem_application::SettingsRepository;
        use rustymem_domain::RevealConfirm;

        let fresh = SqliteStore::open_in_memory().unwrap();
        assert_eq!(fresh.schema_version().unwrap(), 8);
        assert_eq!(reveal_confirm(&fresh), None);
        assert_eq!(fresh.load().unwrap().reveal_confirm, RevealConfirm::On);

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.db");
        let old = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..3] {
            old.execute_batch(sql).unwrap();
        }
        old.execute_batch(
            "INSERT INTO settings (key, value) VALUES ('reveal-confirm', 'on');
             PRAGMA user_version = 3;",
        )
        .unwrap();
        drop(old);
        let chosen = SqliteStore::open(&path).unwrap();
        assert_eq!(reveal_confirm(&chosen), Some("on".to_owned()));
    }

    #[test]
    fn a_creation_cut_short_starts_over_as_a_new_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.db");
        // A table of migration 3 already there makes the creation fail at that step.
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE secret_uses (id INTEGER);")
            .unwrap();
        assert!(SqliteStore::open(&path).is_err());
        let left = Connection::open(&path).unwrap();
        let version: i64 = left
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 0, "nothing of the cut creation is kept");
        left.execute_batch("DROP TABLE secret_uses;").unwrap();
        drop(left);
        let store = SqliteStore::open(&path).unwrap();
        assert_eq!(
            reveal_confirm(&store),
            None,
            "approvals keep their default, on"
        );
    }

    #[test]
    fn a_database_from_a_newer_version_is_refused_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("memory.db");
        Connection::open(&path)
            .unwrap()
            .execute_batch("CREATE TABLE future (x); PRAGMA user_version = 99;")
            .unwrap();
        assert!(matches!(
            SqliteStore::open(&path),
            Err(AppError::Storage { .. })
        ));
        let reopened = Connection::open(&path).unwrap();
        let version: i64 = reopened
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .unwrap();
        assert_eq!(version, 99);
        let journal: String = reopened
            .pragma_query_value(None, "journal_mode", |row| row.get(0))
            .unwrap();
        assert_eq!(journal, "delete");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
            assert_ne!(mode, 0o600, "the file mode was changed");
        }
    }

    #[test]
    fn deleting_or_changing_a_credential_drops_its_remembered_approvals() {
        let store = SqliteStore::open_in_memory().unwrap();
        let grants = |store: &SqliteStore| -> i64 {
            store
                .connection
                .query_row("SELECT count(*) FROM approval_grants", [], |row| row.get(0))
                .unwrap()
        };
        let insert = "INSERT INTO topics (name, created_at, updated_at) VALUES ('t', 1, 1);
             INSERT INTO credentials (name, topic_id, kind, has_secret, created_at, updated_at)
             VALUES ('box', 1, 'ssh', 1, 1, 1);
             INSERT INTO approval_grants VALUES ('box', 'ssh', 9999999999);";
        store.connection.execute_batch(insert).unwrap();
        store
            .connection
            .execute_batch("DELETE FROM credentials WHERE name = 'box';")
            .unwrap();
        assert_eq!(grants(&store), 0, "deleted with the credential");
        store
            .connection
            .execute_batch(
                "INSERT INTO credentials (name, topic_id, kind, has_secret, created_at, updated_at)
                 VALUES ('box', 1, 'ssh', 1, 1, 1);
                 INSERT INTO approval_grants VALUES ('box', 'ssh', 9999999999);
                 UPDATE credentials SET host = 'elsewhere' WHERE name = 'box';",
            )
            .unwrap();
        assert_eq!(grants(&store), 0, "dropped when the credential changes");
        store
            .connection
            .execute_batch(
                "INSERT INTO approval_grants VALUES ('box', 'ssh', 9999999999);
                 INSERT INTO settings (key, value) VALUES ('approval-window', '5');",
            )
            .unwrap();
        assert_eq!(grants(&store), 0, "dropped when the window changes");
    }
}
