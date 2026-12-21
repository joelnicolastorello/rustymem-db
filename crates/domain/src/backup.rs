//! Automatic daily backups: where they go, how many stay and how they are named.

use std::path::Path;

use crate::error::{DomainError, Field, Reason, parse_in_range};
use crate::text::check_line;
use crate::time::Timestamp;

const FOLDER_MAX: usize = 1024;
const NAME_PREFIX: &str = "memory-";
const NAME_SUFFIX: &str = ".db";

/// Folder for automatic daily backups, or none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackupDir {
    Off,
    Folder(String),
}

impl BackupDir {
    /// Parses `off` or an absolute folder path.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        let trimmed = raw.trim();
        if trimmed == "off" {
            return Ok(Self::Off);
        }
        check_line(trimmed, Field::SettingValue, FOLDER_MAX)?;
        if !Path::new(trimmed).is_absolute() {
            return Err(DomainError::new(Field::SettingValue, Reason::NotAbsolute));
        }
        Ok(Self::Folder(trimmed.to_owned()))
    }

    /// The setting text: `off` or the folder.
    #[must_use]
    pub fn as_str(&self) -> &str {
        match self {
            Self::Off => "off",
            Self::Folder(folder) => folder,
        }
    }
}

/// How many daily backups stay in the folder, from 1 to 365.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BackupKeep(u32);

impl BackupKeep {
    /// Parses and checks the number of backups to keep.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        parse_in_range(raw, Field::SettingValue, 1, 365).map(Self)
    }

    /// The number of backups.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Where daily backups go and how many stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupPolicy {
    pub dir: BackupDir,
    pub keep: BackupKeep,
}

impl Default for BackupPolicy {
    // Off until a folder is chosen; thirty backups once it is.
    fn default() -> Self {
        Self {
            dir: BackupDir::Off,
            keep: BackupKeep(30),
        }
    }
}

/// The folder, inside the backup folder, that holds one database's daily backups: a short tag
/// of the database's full path, so two databases sharing a backup folder never skip or prune
/// each other's copies.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupOwner(String);

impl BackupOwner {
    /// The tag of the database at `path` (its full path as text); FNV-1a, stable across builds.
    #[must_use]
    pub fn of_database(path: &str) -> Self {
        let hash = path.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
        Self(format!("db-{hash:016x}"))
    }

    /// The folder name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// File name of one automatic backup, `memory-YYYY-MM-DD.db`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct DailyBackupName(String);

impl DailyBackupName {
    /// The name of the backup for the day of a moment, in UTC.
    #[must_use]
    pub fn of_day(moment: Timestamp) -> Self {
        Self(format!("{NAME_PREFIX}{}{NAME_SUFFIX}", moment.civil_date()))
    }

    /// Accepts only names that `of_day` writes, so no other file is ever taken for a backup.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        let date = value
            .strip_prefix(NAME_PREFIX)
            .and_then(|rest| rest.strip_suffix(NAME_SUFFIX));
        if date.is_some_and(is_date) {
            Ok(Self(value.to_owned()))
        } else {
            Err(DomainError::new(Field::BackupFile, Reason::BadCharacter))
        }
    }

    /// The file name.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Whether a text is a real day written `YYYY-MM-DD`.
fn is_date(text: &str) -> bool {
    let shaped = text.len() == 10
        && text.char_indices().all(|(index, c)| {
            if index == 4 || index == 7 {
                c == '-'
            } else {
                c.is_ascii_digit()
            }
        });
    let number =
        |range: std::ops::Range<usize>| text.get(range).and_then(|part| part.parse::<u32>().ok());
    let (Some(year), Some(month), Some(day)) = (number(0..4), number(5..7), number(8..10)) else {
        return false;
    };
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let days = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => 0,
    };
    shaped && (1..=days).contains(&day)
}

/// The oldest backups beyond the number to keep, oldest first. Only days up to `today` count:
/// a copy dated later (a clock that was wrong) is neither kept in place of today's nor deleted,
/// so today's copy always stays.
#[must_use]
pub fn expired_backups(
    mut names: Vec<DailyBackupName>,
    keep: BackupKeep,
    today: &DailyBackupName,
) -> Vec<DailyBackupName> {
    names.retain(|name| name <= today);
    names.sort();
    names.dedup();
    let keep = usize::try_from(keep.get()).unwrap_or(usize::MAX);
    names.truncate(names.len().saturating_sub(keep));
    names
}

/// Whether the newest backup up to today is more than two days old, or there is none; a copy
/// dated after today does not count, and the day counts in UTC.
#[must_use]
pub fn backups_are_stale(names: &[DailyBackupName], now: Timestamp) -> bool {
    let today = DailyBackupName::of_day(now);
    let limit = DailyBackupName::of_day(now.days_before(2));
    names
        .iter()
        .filter(|name| **name <= today)
        .max()
        .is_none_or(|newest| *newest < limit)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn name(text: &str) -> DailyBackupName {
        DailyBackupName::parse(text).unwrap()
    }

    #[test]
    fn folders_must_be_absolute_or_off() {
        assert_eq!(BackupDir::parse(" off ").unwrap(), BackupDir::Off);
        let folder = std::env::temp_dir().join("backups");
        let folder = folder.to_str().unwrap();
        assert_eq!(BackupDir::parse(folder).unwrap().as_str(), folder);
        assert_eq!(
            BackupDir::parse("backups").unwrap_err().reason,
            Reason::NotAbsolute
        );
        assert!(BackupKeep::parse("0").is_err());
    }

    #[test]
    fn only_daily_names_are_backups() {
        let day = DailyBackupName::of_day(Timestamp::from_unix_seconds(1_797_379_200));
        assert_eq!(day.as_str(), "memory-2026-12-16.db");
        assert_eq!(name("memory-2026-12-16.db"), day);
        for other in [
            "memory.db",
            "memory-latest.db",
            "memory-2026-12-16.db.bak",
            "../memory-2026-12-16.db",
            "notes-2026-12-16.db",
            "memory-2026-13-01.db",
            "memory-2026-02-30.db",
            "memory-2026-12-00.db",
        ] {
            assert!(DailyBackupName::parse(other).is_err(), "{other}");
        }
    }

    #[test]
    fn each_database_has_its_own_backup_folder() {
        let one = BackupOwner::of_database("/home/a/memory.db");
        assert_eq!(one, BackupOwner::of_database("/home/a/memory.db"));
        assert_ne!(one, BackupOwner::of_database("/home/a/spare.db"));
        assert!(one.as_str().starts_with("db-") && one.as_str().len() == 19);
        assert!(DailyBackupName::parse("memory-2024-02-29.db").is_ok());
    }

    #[test]
    fn the_newest_backups_stay() {
        let names = vec![
            name("memory-2026-12-16.db"),
            name("memory-2026-12-14.db"),
            name("memory-2026-12-15.db"),
        ];
        let keep = BackupKeep::parse("2").unwrap();
        let today = name("memory-2026-12-16.db");
        assert_eq!(
            expired_backups(names.clone(), keep, &today),
            vec![name("memory-2026-12-14.db")]
        );
        assert_eq!(
            expired_backups(names, BackupKeep::parse("5").unwrap(), &today),
            []
        );
    }

    #[test]
    fn a_copy_dated_in_the_future_never_pushes_out_today() {
        let names = vec![name("memory-2027-01-01.db"), name("memory-2026-12-16.db")];
        let today = name("memory-2026-12-16.db");
        assert_eq!(
            expired_backups(names, BackupKeep::parse("1").unwrap(), &today),
            []
        );
        let now = Timestamp::from_unix_seconds(1_797_379_200 + 3600);
        assert!(backups_are_stale(&[name("memory-2027-01-01.db")], now));
    }

    #[test]
    fn backups_are_stale_after_two_days_or_when_missing() {
        let now = Timestamp::from_unix_seconds(1_797_379_200 + 3600);
        let fresh = [name("memory-2026-12-14.db"), name("memory-2026-12-01.db")];
        assert!(!backups_are_stale(&fresh, now));
        assert!(backups_are_stale(&[name("memory-2026-12-13.db")], now));
        assert!(backups_are_stale(&[], now));
    }
}
