//! Consistent copies of the database with `VACUUM INTO`.

use std::fs;
use std::path::{Path, PathBuf};

use rustymem_application::{AppError, DatabaseBackup, Entity};

use super::{SqliteStore, create_private_dir, restrict_file, storage};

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
            1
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
}
