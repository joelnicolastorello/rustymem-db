//! Consistent copies of the database with `VACUUM INTO`, and restores of a checked image.

use std::fs;
use std::path::Path;

use rustymem_application::{AppError, DatabaseBackup, Entity};
use rustymem_domain::CredentialName;

use super::restore::Staged;
use super::{SqliteStore, create_private_dir, restrict_file, storage};
use crate::private_files::{create_private_file, private_temp_dir};

impl DatabaseBackup for SqliteStore {
    // Writes a compact copy into a private, unique folder next to the final name, then publishes
    // it with a link that fails when the name is taken, so two copies never share one file and a
    // copy cut short never takes the final name; the file is readable only by the user.
    fn copy_to(&self, file: &Path) -> Result<(), AppError> {
        if file.symlink_metadata().is_ok() {
            return Err(taken(file));
        }
        let parent = file.parent().unwrap_or_else(|| Path::new("."));
        create_private_dir(parent)?;
        let staging =
            private_temp_dir(".rustymem-copy.", Some(parent)).map_err(|error| files(&error))?;
        let partial = staging.path().join("copy.db");
        // SQLite fills an empty file it finds and keeps its mode, so the copy is never readable
        // by others, not even while it is written.
        drop(create_private_file(&partial).map_err(|error| files(&error))?);
        let target = partial.to_str().ok_or_else(|| AppError::Files {
            detail: format!("{}: the path is not valid UTF-8", file.display()),
        })?;
        self.connection
            .execute("VACUUM INTO ?1", [target])
            .map_err(storage)?;
        restrict_file(&partial)?;
        publish(&partial, file)
    }

    // Copies into a private temporary folder, reads the copy and lets the folder go.
    fn snapshot(&self) -> Result<Vec<u8>, AppError> {
        let dir = private_temp_dir("rustymem-snapshot-", None).map_err(|error| files(&error))?;
        let file = dir.path().join("snapshot.db");
        self.copy_to(&file)?;
        fs::read(&file).map_err(|error| files(&error))
    }

    fn inspect(&self, image: &[u8]) -> Result<Vec<CredentialName>, AppError> {
        Staged::new(image)?.stored_secrets()
    }

    // SQLite's count of commits by other connections, as this connection last saw it.
    fn change_mark(&self) -> Result<i64, AppError> {
        self.connection
            .pragma_query_value(None, "data_version", |row| row.get(0))
            .map_err(storage)
    }

    fn holds_history(&self) -> Result<bool, AppError> {
        self.connection
            .query_row(HISTORY, [], |row| row.get(0))
            .map_err(storage)
    }

    // Checks and upgrades the image in a private copy, then replaces the rows in one step.
    fn restore(&self, image: &[u8]) -> Result<(), AppError> {
        let staged = Staged::new(image)?;
        self.replace_rows(staged.rows())
    }
}

/// Whether the secret log or the seal holds anything.
const HISTORY: &str = r"
SELECT EXISTS (SELECT 1 FROM secret_uses) OR EXISTS (SELECT 1 FROM integrity)";

/// Gives a finished copy its final name; a name taken meanwhile fails with `AlreadyExists` and
/// keeps the file that holds it.
fn publish(partial: &Path, file: &Path) -> Result<(), AppError> {
    match fs::hard_link(partial, file) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Err(taken(file)),
        Err(error) => Err(AppError::Files {
            detail: format!("{}: {error}", file.display()),
        }),
    }
}

/// The error for a file name already in use.
fn taken(file: &Path) -> AppError {
    AppError::AlreadyExists {
        entity: Entity::File,
        name: file.display().to_string(),
    }
}

/// Converts an input or output error of the temporary files.
fn files(error: &std::io::Error) -> AppError {
    AppError::Files {
        detail: error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use rusqlite::Connection;
    use rustymem_application::{BundleFailure, DatabaseBackup, UnitOfWork};

    use super::super::MIGRATIONS;
    use super::*;

    #[test]
    fn copies_once_and_never_overwrites() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("memory.db")).unwrap();
        store.run(&mut || Ok(())).unwrap();
        let copy = dir.path().join("backups").join("copy.db");
        store.copy_to(&copy).unwrap();
        assert_eq!(
            SqliteStore::open(&copy).unwrap().schema_version().unwrap(),
            10
        );
        let left: Vec<_> = fs::read_dir(copy.parent().unwrap()).unwrap().collect();
        assert_eq!(left.len(), 1);
        assert!(matches!(
            store.copy_to(&copy),
            Err(AppError::AlreadyExists {
                entity: Entity::File,
                ..
            })
        ));
    }

    /// A throwaway store with one topic and one memory.
    fn filled_store(dir: &Path, file: &str) -> SqliteStore {
        let store = SqliteStore::open(&dir.join(file)).unwrap();
        store
            .connection
            .execute_batch(
                "INSERT INTO topics (name, created_at, updated_at) VALUES ('work', 5, 5);
                 INSERT INTO memories (name, topic_id, kind, description, body, created_at, updated_at)
                 VALUES ('kept-note', 1, 'reference', 'Kept', 'Findable words', 5, 6);",
            )
            .unwrap();
        store
    }

    fn memory_count(store: &SqliteStore) -> i64 {
        store
            .connection
            .query_row("SELECT count(*) FROM memories", [], |row| row.get(0))
            .unwrap()
    }

    #[test]
    fn a_snapshot_restores_over_another_open_database() {
        let dir = tempfile::tempdir().unwrap();
        let source = filled_store(dir.path(), "source.db");
        let image = source.snapshot().unwrap();
        assert!(image.starts_with(b"SQLite format 3\0"));
        let target = SqliteStore::open(&dir.path().join("target.db")).unwrap();
        assert_eq!(memory_count(&target), 0);
        target.restore(&image).unwrap();
        assert_eq!(memory_count(&target), 1);
        let hits: i64 = target
            .connection
            .query_row(
                "SELECT count(*) FROM memory_search WHERE memory_search MATCH 'findable'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
        // The reopened file holds the restored data too.
        drop(target);
        let reopened = SqliteStore::open(&dir.path().join("target.db")).unwrap();
        assert_eq!(memory_count(&reopened), 1);
    }

    #[test]
    fn an_image_of_the_first_schema_is_upgraded_after_the_restore() {
        let dir = tempfile::tempdir().unwrap();
        let old_path = dir.path().join("old.db");
        let old = Connection::open(&old_path).unwrap();
        old.execute_batch(MIGRATIONS[0]).unwrap();
        old.execute_batch("PRAGMA user_version = 1;").unwrap();
        drop(old);
        let image = fs::read(&old_path).unwrap();
        let target = SqliteStore::open(&dir.path().join("target.db")).unwrap();
        target.restore(&image).unwrap();
        assert_eq!(target.schema_version().unwrap(), 10);
        target
            .connection
            .execute_batch("SELECT read_count FROM memories")
            .unwrap();
    }

    #[test]
    fn a_bad_image_is_refused_and_the_database_stays_as_it_was() {
        let dir = tempfile::tempdir().unwrap();
        let target = filled_store(dir.path(), "target.db");
        let newer = dir.path().join("newer.db");
        let future = Connection::open(&newer).unwrap();
        future
            .execute_batch("CREATE TABLE t (x); PRAGMA user_version = 99;")
            .unwrap();
        drop(future);
        let blank = dir.path().join("blank.db");
        let unversioned = Connection::open(&blank).unwrap();
        unversioned.execute_batch("CREATE TABLE t (x);").unwrap();
        drop(unversioned);
        let images = [
            b"not a database at all, just text that is long enough".to_vec(),
            fs::read(&newer).unwrap(),
            fs::read(&blank).unwrap(),
        ];
        for image in images {
            assert!(matches!(
                target.restore(&image),
                Err(AppError::Bundle(BundleFailure::DatabaseImage))
            ));
        }
        assert_eq!(memory_count(&target), 1);
    }

    #[test]
    fn a_name_taken_while_copying_keeps_the_file_that_holds_it() {
        let dir = tempfile::tempdir().unwrap();
        let partial = dir.path().join("partial.db");
        let file = dir.path().join("copy.db");
        fs::write(&partial, b"new").unwrap();
        fs::write(&file, b"first").unwrap();
        assert!(matches!(
            publish(&partial, &file),
            Err(AppError::AlreadyExists { .. })
        ));
        assert_eq!(fs::read(&file).unwrap(), b"first");
    }

    #[test]
    fn an_image_with_rows_this_build_cannot_use_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = filled_store(dir.path(), "target.db");
        let rows = [
            "INSERT INTO hook_sessions VALUES ('s1', 0, 5000000000, 0, 1)",
            "INSERT INTO hook_sessions VALUES ('bad id with spaces', 0, 0, 0, 1)",
            "INSERT INTO secret_uses (at, action, credential, command, outcome)
             VALUES (1, 'reveal', 'Not A Name!', NULL, 'denied')",
        ];
        for (index, row) in rows.iter().enumerate() {
            let source = filled_store(dir.path(), &format!("source-{index}.db"));
            source.connection.execute_batch(row).unwrap();
            assert!(
                matches!(
                    target.restore(&source.snapshot().unwrap()),
                    Err(AppError::Bundle(BundleFailure::DatabaseImage))
                ),
                "{row}"
            );
        }
        assert_eq!(memory_count(&target), 1);
    }

    #[test]
    fn a_sound_image_of_another_application_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let target = filled_store(dir.path(), "target.db");
        let foreign = dir.path().join("foreign.db");
        Connection::open(&foreign)
            .unwrap()
            .execute_batch("CREATE TABLE notes (x); PRAGMA user_version = 7;")
            .unwrap();
        assert!(matches!(
            target.restore(&fs::read(&foreign).unwrap()),
            Err(AppError::Bundle(BundleFailure::DatabaseImage))
        ));
        assert_eq!(memory_count(&target), 1);
    }

    #[test]
    fn a_restored_image_brings_no_remembered_approvals() {
        let dir = tempfile::tempdir().unwrap();
        let source = filled_store(dir.path(), "source.db");
        source
            .connection
            .execute_batch(
                "INSERT INTO credentials (name, topic_id, kind, has_secret, created_at, updated_at)
                 VALUES ('box', 1, 'ssh', 1, 1, 1);
                 INSERT INTO approval_grants VALUES ('box', 'ssh', 9999999999);",
            )
            .unwrap();
        let target = SqliteStore::open(&dir.path().join("target.db")).unwrap();
        target.restore(&source.snapshot().unwrap()).unwrap();
        let grants: i64 = target
            .connection
            .query_row("SELECT count(*) FROM approval_grants", [], |row| row.get(0))
            .unwrap();
        assert_eq!(grants, 0);
    }

    #[test]
    fn an_image_whose_search_index_went_stale_is_searchable_after_the_restore() {
        let dir = tempfile::tempdir().unwrap();
        let source = filled_store(dir.path(), "source.db");
        // An inert trigger under the real name: the body changes, the index does not.
        source
            .connection
            .execute_batch(
                "DROP TRIGGER memories_after_update;
                 CREATE TRIGGER memories_after_update AFTER UPDATE OF name, description, body
                 ON memories BEGIN SELECT 1; END;
                 UPDATE memories SET body = 'Zebra crossing' WHERE name = 'kept-note';",
            )
            .unwrap();
        let target = SqliteStore::open(&dir.path().join("target.db")).unwrap();
        target.restore(&source.snapshot().unwrap()).unwrap();
        let hits: i64 = target
            .connection
            .query_row(
                "SELECT count(*) FROM memory_search WHERE memory_search MATCH 'zebra'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert_eq!(hits, 1);
        target
            .connection
            .execute_batch(super::super::restore::SEARCH_CHECKS)
            .unwrap();
    }

    #[test]
    fn a_restore_rolled_back_with_its_transaction_leaves_the_rows_as_they_were() {
        let dir = tempfile::tempdir().unwrap();
        let image = SqliteStore::open(&dir.path().join("empty.db"))
            .unwrap()
            .snapshot()
            .unwrap();
        let target = filled_store(dir.path(), "target.db");
        let failed = target.run(&mut || {
            target.restore(&image)?;
            Err(AppError::Conflict)
        });
        assert!(matches!(failed, Err(AppError::Conflict)));
        assert_eq!(memory_count(&target), 1);
    }

    #[test]
    fn a_secret_log_entry_alone_is_history_a_restore_would_lose() {
        let store = SqliteStore::open_in_memory().unwrap();
        assert!(!store.holds_history().unwrap());
        store
            .connection
            .execute_batch(
                "INSERT INTO secret_uses (at, action, credential, command, outcome)
                 VALUES (1, 'reveal', 'box', NULL, 'denied')",
            )
            .unwrap();
        assert!(store.holds_history().unwrap());
    }

    #[test]
    fn the_change_mark_moves_only_with_another_writer() {
        let dir = tempfile::tempdir().unwrap();
        let store = filled_store(dir.path(), "memory.db");
        let before = store.change_mark().unwrap();
        store
            .connection
            .execute_batch("UPDATE memories SET pinned = 1")
            .unwrap();
        assert_eq!(store.change_mark().unwrap(), before);
        Connection::open(dir.path().join("memory.db"))
            .unwrap()
            .execute_batch("UPDATE memories SET pinned = 0")
            .unwrap();
        assert_ne!(store.change_mark().unwrap(), before);
    }

    #[test]
    fn inspecting_an_image_names_its_stored_secrets_and_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let source = filled_store(dir.path(), "source.db");
        source
            .connection
            .execute_batch(
                "INSERT INTO credentials (name, topic_id, kind, has_secret, created_at, updated_at)
                 VALUES ('box', 1, 'ssh', 1, 1, 1), ('bare', 1, 'ssh', 0, 1, 1);",
            )
            .unwrap();
        let target = filled_store(dir.path(), "target.db");
        let names = target.inspect(&source.snapshot().unwrap()).unwrap();
        assert_eq!(
            names.iter().map(CredentialName::as_str).collect::<Vec<_>>(),
            ["box"]
        );
        assert_eq!(memory_count(&target), 1);
        assert!(matches!(
            target.inspect(b"not a database at all, just some text"),
            Err(AppError::Bundle(BundleFailure::DatabaseImage))
        ));
    }
}
