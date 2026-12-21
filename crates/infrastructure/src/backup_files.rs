//! The folder of automatic daily backups.

use std::fs::{self, File};
use std::io::{ErrorKind, Read};
use std::path::Path;

use rusqlite::{Connection, OpenFlags};
use rustymem_application::{AppError, BackupFolder};
use rustymem_domain::DailyBackupName;

use crate::sqlite::SCHEMA_VERSION;

/// Bytes every SQLite file starts with.
const MAGIC: &[u8; 16] = b"SQLite format 3\0";
/// Bytes of the file header that hold the page size and the page count.
const HEADER: usize = 32;

/// Lists and deletes daily backups; any other file in the folder is never touched.
pub struct BackupFiles;

/// Converts an input or output error, naming the path.
fn failure(path: &Path, error: &std::io::Error) -> AppError {
    AppError::Files {
        detail: format!("{}: {error}", path.display()),
    }
}

impl BackupFolder for BackupFiles {
    // Regular files named like a daily backup that pass the checks of a copy; a missing folder
    // has none.
    fn daily_backups(&self, dir: &Path) -> Result<Vec<DailyBackupName>, AppError> {
        Ok(scan(dir)?.0)
    }

    // Regular files named like a daily backup that fail them: empty, cut or damaged.
    fn damaged_backups(&self, dir: &Path) -> Result<Vec<DailyBackupName>, AppError> {
        Ok(scan(dir)?.1)
    }

    fn remove(&self, dir: &Path, name: &DailyBackupName) -> Result<(), AppError> {
        let path = dir.join(name.as_str());
        fs::remove_file(&path).map_err(|error| failure(&path, &error))
    }
}

// The valid and the damaged daily backups of a folder; other files and folders are ignored.
fn scan(dir: &Path) -> Result<(Vec<DailyBackupName>, Vec<DailyBackupName>), AppError> {
    let entries = match fs::read_dir(dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Default::default()),
        Err(error) => return Err(failure(dir, &error)),
    };
    let (mut valid, mut damaged) = (Vec::new(), Vec::new());
    for entry in entries {
        let entry = entry.map_err(|error| failure(dir, &error))?;
        let name = entry.file_name();
        let parsed = name.to_str().map(DailyBackupName::parse);
        let (true, Some(Ok(backup))) = (entry.file_type().is_ok_and(|kind| kind.is_file()), parsed)
        else {
            continue;
        };
        if is_sound(&entry.path()) {
            valid.push(backup);
        } else {
            damaged.push(backup);
        }
    }
    Ok((valid, damaged))
}

// Whether the file is a whole database of a known version that opens read-only and passes
// SQLite's quick check; any failure to find out counts as not sound.
fn is_sound(path: &Path) -> bool {
    whole_file(path).unwrap_or(false) && opens_clean(path).unwrap_or(false)
}

// The file starts with SQLite's header and holds every page the header counts.
fn whole_file(path: &Path) -> std::io::Result<bool> {
    let mut file = File::open(path)?;
    let mut header = [0_u8; HEADER];
    if file.read_exact(&mut header).is_err() || &header[..16] != MAGIC {
        return Ok(false);
    }
    let size = match u16::from_be_bytes([header[16], header[17]]) {
        1 => 65_536,
        other => u64::from(other),
    };
    let pages = u64::from(u32::from_be_bytes([
        header[28], header[29], header[30], header[31],
    ]));
    Ok(size >= 512 && file.metadata()?.len() >= pages.saturating_mul(size))
}

// The `file:` address that opens a database as an unchanging file: no lock, and never a `-wal` or
// `-shm` file made next to it, although a copy keeps the write-ahead mode of its source.
fn immutable_address(path: &Path) -> Option<String> {
    let text = path.to_str()?;
    let text = if cfg!(windows) {
        text.replace('\\', "/")
    } else {
        text.to_owned()
    };
    let rooted = if text.starts_with('/') {
        text
    } else {
        format!("/{text}")
    };
    let mut address = String::from("file://");
    for byte in rooted.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/:".contains(&byte) {
            address.push(char::from(byte));
        } else {
            address.push('%');
            for nibble in [byte >> 4, byte & 0x0f] {
                let digit = char::from_digit(u32::from(nibble), 16).unwrap_or('0');
                address.push(digit.to_ascii_uppercase());
            }
        }
    }
    address.push_str("?immutable=1");
    Some(address)
}

// Opens the file read-only and checks its version and its structure.
fn opens_clean(path: &Path) -> rusqlite::Result<bool> {
    let flags = OpenFlags::SQLITE_OPEN_READ_ONLY
        | OpenFlags::SQLITE_OPEN_URI
        | OpenFlags::SQLITE_OPEN_NO_MUTEX;
    let Some(address) = immutable_address(path) else {
        return Ok(false);
    };
    let connection = Connection::open_with_flags(address, flags)?;
    let version: i64 = connection.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if !(1..=i64::try_from(SCHEMA_VERSION).unwrap_or(0)).contains(&version) {
        return Ok(false);
    }
    let verdict: String = connection.pragma_query_value(None, "quick_check", |row| row.get(0))?;
    Ok(verdict == "ok")
}

#[cfg(test)]
mod tests {
    use rustymem_application::DatabaseBackup;

    use super::*;
    use crate::sqlite::SqliteStore;

    // A real copy of a database with one memory, written where a daily backup goes.
    fn real_copy(dir: &Path, name: &str) -> std::path::PathBuf {
        let store = SqliteStore::open(&dir.join("source.db")).unwrap();
        let file = dir.join("backups").join(name);
        store.copy_to(&file).unwrap();
        file
    }

    #[test]
    fn only_valid_daily_backup_files_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        let good = real_copy(dir.path(), "memory-2026-12-15.db");
        let folder = good.parent().unwrap();
        for file in ["notes.txt", "memory-latest.db"] {
            fs::write(folder.join(file), "x").unwrap();
        }
        fs::create_dir(folder.join("memory-2026-12-14.db")).unwrap();
        // Text, an empty file and a file under a backup's name are not backups.
        fs::write(folder.join("memory-2026-12-13.db"), "").unwrap();
        fs::write(folder.join("memory-2026-12-12.db"), "not a database").unwrap();
        let names = BackupFiles.daily_backups(folder).unwrap();
        assert_eq!(
            names,
            [DailyBackupName::parse("memory-2026-12-15.db").unwrap()]
        );
        let mut damaged = BackupFiles.damaged_backups(folder).unwrap();
        damaged.sort_by(|a, b| a.as_str().cmp(b.as_str()));
        assert_eq!(
            damaged,
            [
                DailyBackupName::parse("memory-2026-12-12.db").unwrap(),
                DailyBackupName::parse("memory-2026-12-13.db").unwrap(),
            ]
        );
        BackupFiles.remove(folder, &names[0]).unwrap();
        assert_eq!(BackupFiles.daily_backups(folder).unwrap(), []);
        assert!(folder.join("notes.txt").exists());
        let missing = dir.path().join("missing");
        assert_eq!(BackupFiles.daily_backups(&missing).unwrap(), []);
        assert_eq!(BackupFiles.damaged_backups(&missing).unwrap(), []);
    }

    #[test]
    fn checking_a_copy_leaves_no_files_beside_it_even_in_a_folder_with_odd_names() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("source.db")).unwrap();
        let folder = dir.path().join("my backups #1 100%");
        store.copy_to(&folder.join("memory-2026-12-16.db")).unwrap();
        let before = fs::read_dir(&folder).unwrap().count();
        assert_eq!(BackupFiles.daily_backups(&folder).unwrap().len(), 1);
        assert_eq!(BackupFiles.damaged_backups(&folder).unwrap(), []);
        assert_eq!(fs::read_dir(&folder).unwrap().count(), before);
    }

    #[test]
    fn a_truncated_or_altered_copy_is_not_a_backup() {
        let dir = tempfile::tempdir().unwrap();
        let store = SqliteStore::open(&dir.path().join("source.db")).unwrap();
        let folder = dir.path().join("backups");
        store.copy_to(&folder.join("memory-2026-12-16.db")).unwrap();
        let whole = fs::read(folder.join("memory-2026-12-16.db")).unwrap();
        assert!(whole.len() > 4096);
        let sound = |bytes: &[u8]| {
            let file = folder.join("memory-2026-12-15.db");
            fs::write(&file, bytes).unwrap();
            BackupFiles.daily_backups(&folder).unwrap().len() == 2
        };
        assert!(sound(&whole));
        assert!(!sound(&whole[..1]), "one byte");
        assert!(!sound(&whole[..100]), "the header only");
        assert!(!sound(&whole[..whole.len() - 4096]), "a page short");
        let mut garbled = whole.clone();
        garbled[..16].copy_from_slice(b"not sqlite here!");
        assert!(!sound(&garbled), "another file");
        let mut future = whole;
        // The user version, a number this build does not know.
        future[60..64].copy_from_slice(&99_u32.to_be_bytes());
        assert!(!sound(&future), "a newer schema");
    }
}
