//! Consistent copies of the database with `VACUUM INTO`.

use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{Connection, MAIN_DB, OpenFlags};
use rustymem_application::{AppError, BundleFailure, DatabaseBackup, Entity};

use super::{BUSY_TIMEOUT_MS, MIGRATIONS, SqliteStore, create_private_dir, restrict_file, storage};

impl DatabaseBackup for SqliteStore {
    // Refuses an existing file and writes a compact copy under a temporary name, so a copy cut
    // short never takes the final name; the file is readable only by the user.
    fn copy_to(&self, file: &Path) -> Result<(), AppError> {
        if file.symlink_metadata().is_ok() {
            return Err(AppError::AlreadyExists {
                entity: Entity::File,
                name: file.display().to_string(),
            });
        }
        let parent = file.parent().unwrap_or_else(|| Path::new("."));
        create_private_dir(parent)?;
        let partial = partial_path(file);
        let target = partial.to_str().ok_or_else(|| AppError::Files {
            detail: format!("{}: the path is not valid UTF-8", file.display()),
        })?;
        self.connection
            .execute("VACUUM INTO ?1", [target])
            .map_err(storage)?;
        restrict_file(&partial)?;
        fs::rename(&partial, file).map_err(|error| AppError::Files {
            detail: format!("{}: {error}", file.display()),
        })
    }

    // Copies into a private temporary folder, reads the copy and lets the folder go.
    fn snapshot(&self) -> Result<Vec<u8>, AppError> {
        let dir = tempfile::tempdir().map_err(|error| files(&error))?;
        let file = dir.path().join("snapshot.db");
        self.copy_to(&file)?;
        fs::read(&file).map_err(|error| files(&error))
    }

    // Checks the image in a temporary file, copies it over the open database with the backup API
    // and runs the migrations so an older image is upgraded.
    fn restore(&self, image: &[u8]) -> Result<(), AppError> {
        let dir = tempfile::tempdir().map_err(|error| files(&error))?;
        let source = dir.path().join("image.db");
        fs::write(&source, image).map_err(|error| files(&error))?;
        check_image(&source)?;
        let path = self
            .connection
            .path()
            .filter(|path| !path.is_empty())
            .ok_or_else(|| AppError::Storage {
                detail: "the database is not a file, so it cannot be replaced".to_owned(),
            })?;
        let cached = self.schema_cookie()?;
        let mut target = Connection::open(path).map_err(storage)?;
        target
            .pragma_update(None, "busy_timeout", BUSY_TIMEOUT_MS)
            .map_err(storage)?;
        target
            .restore(MAIN_DB, &source, None::<fn(rusqlite::backup::Progress)>)
            .map_err(storage)?;
        // A new cookie makes the open connection drop the schema it cached before the restore.
        target
            .pragma_update(None, "schema_version", cached.wrapping_add(1))
            .map_err(storage)?;
        drop(target);
        // Running one query now makes SQLite see the new cookie and reload the schema.
        self.connection
            .query_row("SELECT count(*) FROM sqlite_master", [], |row| {
                row.get::<_, i64>(0)
            })
            .map_err(storage)?;
        self.migrate()
    }
}

impl SqliteStore {
    // The schema cookie the open connection has cached.
    fn schema_cookie(&self) -> Result<i64, AppError> {
        self.connection
            .pragma_query_value(None, "schema_version", |row| row.get(0))
            .map_err(storage)
    }
}

/// Converts an input or output error of the temporary files.
fn files(error: &std::io::Error) -> AppError {
    AppError::Files {
        detail: error.to_string(),
    }
}

/// Opens an image read-only and requires a sound database of a schema this build supports; any
/// other outcome is a bad image, even when the file is not a database at all.
fn check_image(source: &Path) -> Result<(), AppError> {
    let bad = || AppError::Bundle(BundleFailure::DatabaseImage);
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

/// A hidden name next to the final file, unique to this process.
fn partial_path(file: &Path) -> PathBuf {
    let name = file
        .file_name()
        .map_or_else(String::new, |name| name.to_string_lossy().into_owned());
    file.with_file_name(format!(".{name}.{}.partial", std::process::id()))
}

#[cfg(test)]
mod tests {
    use rustymem_application::{DatabaseBackup, UnitOfWork};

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
            2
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
        assert_eq!(target.schema_version().unwrap(), 2);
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
    fn an_in_memory_database_cannot_be_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let image = filled_store(dir.path(), "source.db").snapshot().unwrap();
        let store = SqliteStore::open_in_memory().unwrap();
        assert!(matches!(
            store.restore(&image),
            Err(AppError::Storage { .. })
        ));
    }
}
