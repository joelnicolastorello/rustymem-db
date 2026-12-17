//! The folder of automatic daily backups.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use rustymem_application::{AppError, BackupFolder};
use rustymem_domain::DailyBackupName;

/// Lists and deletes daily backups; any other file in the folder is never touched.
pub struct BackupFiles;

/// Converts an input or output error, naming the path.
fn failure(path: &Path, error: &std::io::Error) -> AppError {
    AppError::Files {
        detail: format!("{}: {error}", path.display()),
    }
}

impl BackupFolder for BackupFiles {
    // Regular files whose name is a daily backup name; a missing folder has none.
    fn daily_backups(&self, dir: &Path) -> Result<Vec<DailyBackupName>, AppError> {
        let entries = match fs::read_dir(dir) {
            Ok(entries) => entries,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(failure(dir, &error)),
        };
        let mut names = Vec::new();
        for entry in entries {
            let entry = entry.map_err(|error| failure(dir, &error))?;
            let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
            let name = entry.file_name();
            let parsed = name.to_str().map(DailyBackupName::parse);
            if let (true, Some(Ok(backup))) = (is_file, parsed) {
                names.push(backup);
            }
        }
        Ok(names)
    }

    fn remove(&self, dir: &Path, name: &DailyBackupName) -> Result<(), AppError> {
        let path = dir.join(name.as_str());
        fs::remove_file(&path).map_err(|error| failure(&path, &error))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_daily_backup_files_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["memory-2026-12-15.db", "notes.txt", "memory-latest.db"] {
            fs::write(dir.path().join(file), "x").unwrap();
        }
        fs::create_dir(dir.path().join("memory-2026-12-14.db")).unwrap();
        let names = BackupFiles.daily_backups(dir.path()).unwrap();
        assert_eq!(
            names,
            [DailyBackupName::parse("memory-2026-12-15.db").unwrap()]
        );
        BackupFiles.remove(dir.path(), &names[0]).unwrap();
        assert_eq!(BackupFiles.daily_backups(dir.path()).unwrap(), []);
        assert!(dir.path().join("notes.txt").exists());
        let missing = dir.path().join("missing");
        assert_eq!(BackupFiles.daily_backups(&missing).unwrap(), []);
    }
}
