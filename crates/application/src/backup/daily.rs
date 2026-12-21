//! Use case: keep one automatic backup per day and drop the oldest beyond the limit.

use std::path::PathBuf;

use rustymem_domain::{BackupDir, BackupOwner, DailyBackupName, expired_backups};

use crate::error::AppError;
use crate::ports::{BackupFolder, Clock, DatabaseBackup, SettingsRepository};

/// What the daily backup did.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DailyBackupOutcome {
    /// No backup folder is set.
    Off,
    /// Today's backup already exists.
    AlreadyDone,
    /// Today's backup was written and the oldest beyond the limit were deleted.
    Written { removed: u32 },
}

/// Writes today's backup into the configured folder when it is missing.
pub struct RunDailyBackup<'a> {
    settings: &'a dyn SettingsRepository,
    database: &'a dyn DatabaseBackup,
    folder: &'a dyn BackupFolder,
    clock: &'a dyn Clock,
}

impl<'a> RunDailyBackup<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        settings: &'a dyn SettingsRepository,
        database: &'a dyn DatabaseBackup,
        folder: &'a dyn BackupFolder,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            settings,
            database,
            folder,
            clock,
        }
    }

    /// Writes today's copy once into this database's own folder (`owner`) inside the backup
    /// folder, then keeps only the newest of its backups the settings allow; nothing of another
    /// database is looked at. Only valid copies count: a copy that another session wrote first
    /// counts as done, but a damaged file under today's name is kept, reported and never counted,
    /// and nothing is deleted until a valid copy of today exists. A name taken by anything that
    /// is not a backup is an error and is left alone.
    pub fn execute(&self, owner: &BackupOwner) -> Result<DailyBackupOutcome, AppError> {
        let policy = self.settings.load()?.backup;
        let BackupDir::Folder(folder) = &policy.dir else {
            return Ok(DailyBackupOutcome::Off);
        };
        let dir = PathBuf::from(folder).join(owner.as_str());
        let today = DailyBackupName::of_day(self.clock.now());
        if self.folder.daily_backups(&dir)?.contains(&today) {
            return Ok(DailyBackupOutcome::AlreadyDone);
        }
        if self.folder.damaged_backups(&dir)?.contains(&today) {
            return Err(invalid(&today));
        }
        match self.database.copy_to(&dir.join(today.as_str())) {
            Err(AppError::AlreadyExists { .. })
                if self.folder.daily_backups(&dir)?.contains(&today) =>
            {
                return Ok(DailyBackupOutcome::AlreadyDone);
            }
            other => other?,
        }
        let backups = self.folder.daily_backups(&dir)?;
        if !backups.contains(&today) {
            return Err(invalid(&today));
        }
        let expired = expired_backups(backups, policy.keep, &today);
        for name in &expired {
            self.folder.remove(&dir, name)?;
        }
        Ok(DailyBackupOutcome::Written {
            removed: u32::try_from(expired.len()).unwrap_or(u32::MAX),
        })
    }
}

/// The error for a file under a backup's name that is not a valid copy.
fn invalid(name: &DailyBackupName) -> AppError {
    AppError::BackupInvalid {
        name: name.as_str().to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use rustymem_domain::{SettingKey, Settings, Timestamp};

    use super::*;

    /// A backup folder in memory and the settings that point at it.
    struct Fakes {
        settings: Settings,
        names: RefCell<Vec<DailyBackupName>>,
        copies: RefCell<Vec<PathBuf>>,
        /// Today's name is taken by something that is not a backup (a folder).
        taken: RefCell<bool>,
        /// Names of damaged files in the folder.
        damaged: RefCell<Vec<DailyBackupName>>,
        /// The next copy is written cut, so it never counts as a backup.
        cut: RefCell<bool>,
    }

    impl SettingsRepository for Fakes {
        fn load(&self) -> Result<Settings, AppError> {
            Ok(self.settings.clone())
        }
        fn store(&self, _: SettingKey, _: &Settings) -> Result<(), AppError> {
            Ok(())
        }
    }

    impl DatabaseBackup for Fakes {
        fn copy_to(&self, file: &Path) -> Result<(), AppError> {
            if file.ends_with("memory-2026-12-16.db") && *self.taken.borrow() {
                return Err(AppError::AlreadyExists {
                    entity: crate::error::Entity::File,
                    name: file.display().to_string(),
                });
            }
            self.copies.borrow_mut().push(file.to_path_buf());
            if let Some(name) = file.file_name().and_then(|name| name.to_str()) {
                let name = DailyBackupName::parse(name).unwrap();
                if *self.cut.borrow() {
                    self.damaged.borrow_mut().push(name);
                } else {
                    self.names.borrow_mut().push(name);
                }
            }
            Ok(())
        }
        fn snapshot(&self) -> Result<Vec<u8>, AppError> {
            Ok(Vec::new())
        }
        fn inspect(&self, _: &[u8]) -> Result<Vec<rustymem_domain::CredentialName>, AppError> {
            Ok(Vec::new())
        }
        fn change_mark(&self) -> Result<i64, AppError> {
            Ok(0)
        }
        fn holds_history(&self) -> Result<bool, AppError> {
            Ok(false)
        }
        fn restore(&self, _: &[u8]) -> Result<(), AppError> {
            Ok(())
        }
    }

    impl BackupFolder for Fakes {
        fn daily_backups(&self, _: &Path) -> Result<Vec<DailyBackupName>, AppError> {
            Ok(self.names.borrow().clone())
        }
        fn damaged_backups(&self, _: &Path) -> Result<Vec<DailyBackupName>, AppError> {
            Ok(self.damaged.borrow().clone())
        }
        fn remove(&self, _: &Path, name: &DailyBackupName) -> Result<(), AppError> {
            self.names.borrow_mut().retain(|kept| kept != name);
            Ok(())
        }
    }

    impl Clock for Fakes {
        fn now(&self) -> Timestamp {
            Timestamp::from_unix_seconds(1_797_379_200)
        }
    }

    fn fakes(folder: &str, existing: &[&str]) -> Fakes {
        let settings = Settings::default()
            .with(SettingKey::BackupDir, folder)
            .and_then(|settings| settings.with(SettingKey::BackupKeep, "2"))
            .unwrap();
        Fakes {
            settings,
            names: RefCell::new(
                existing
                    .iter()
                    .map(|name| DailyBackupName::parse(name).unwrap())
                    .collect(),
            ),
            copies: RefCell::new(Vec::new()),
            taken: RefCell::new(false),
            damaged: RefCell::new(Vec::new()),
            cut: RefCell::new(false),
        }
    }

    fn owner() -> BackupOwner {
        BackupOwner::of_database("/home/a/memory.db")
    }

    fn run(fakes: &Fakes) -> DailyBackupOutcome {
        RunDailyBackup::new(fakes, fakes, fakes, fakes)
            .execute(&owner())
            .unwrap()
    }

    #[test]
    fn writes_today_once_and_keeps_the_newest() {
        let folder = std::env::temp_dir().join("backups");
        let fakes = fakes(
            folder.to_str().unwrap(),
            &["memory-2026-12-14.db", "memory-2026-12-15.db"],
        );
        assert_eq!(run(&fakes), DailyBackupOutcome::Written { removed: 1 });
        assert_eq!(
            *fakes.copies.borrow(),
            [folder.join(owner().as_str()).join("memory-2026-12-16.db")]
        );
        assert_eq!(run(&fakes), DailyBackupOutcome::AlreadyDone);
        assert_eq!(fakes.copies.borrow().len(), 1);
    }

    #[test]
    fn copies_dated_after_today_never_make_todays_copy_go() {
        let folder = std::env::temp_dir().join("backups");
        let fakes = fakes(
            folder.to_str().unwrap(),
            &["memory-2027-01-01.db", "memory-2027-01-02.db"],
        );
        assert_eq!(run(&fakes), DailyBackupOutcome::Written { removed: 0 });
        assert_eq!(fakes.names.borrow().len(), 3, "nothing was deleted");
    }

    #[test]
    fn nothing_happens_without_a_folder() {
        let fakes = fakes("off", &[]);
        assert_eq!(run(&fakes), DailyBackupOutcome::Off);
        assert!(fakes.copies.borrow().is_empty());
    }

    #[test]
    fn a_name_taken_by_something_else_is_an_error_not_a_backup() {
        let folder = std::env::temp_dir().join("backups");
        let fakes = fakes(folder.to_str().unwrap(), &[]);
        *fakes.taken.borrow_mut() = true;
        let failed = RunDailyBackup::new(&fakes, &fakes, &fakes, &fakes).execute(&owner());
        assert!(matches!(failed, Err(AppError::AlreadyExists { .. })));
    }

    #[test]
    fn a_damaged_copy_under_todays_name_is_kept_reported_and_never_counted() {
        let folder = std::env::temp_dir().join("backups");
        let fakes = fakes(
            folder.to_str().unwrap(),
            &["memory-2026-12-14.db", "memory-2026-12-15.db"],
        );
        let today = DailyBackupName::parse("memory-2026-12-16.db").unwrap();
        fakes.damaged.borrow_mut().push(today.clone());
        let failed = RunDailyBackup::new(&fakes, &fakes, &fakes, &fakes).execute(&owner());
        assert!(
            matches!(failed, Err(AppError::BackupInvalid { ref name }) if name == today.as_str())
        );
        assert!(
            fakes.copies.borrow().is_empty(),
            "nothing was written over it"
        );
        assert_eq!(*fakes.damaged.borrow(), [today], "the file was kept");
        assert_eq!(fakes.names.borrow().len(), 2, "nothing was pruned");
    }

    #[test]
    fn nothing_is_pruned_when_the_new_copy_is_not_valid() {
        let folder = std::env::temp_dir().join("backups");
        let fakes = fakes(
            folder.to_str().unwrap(),
            &[
                "memory-2026-12-13.db",
                "memory-2026-12-14.db",
                "memory-2026-12-15.db",
            ],
        );
        *fakes.cut.borrow_mut() = true;
        let failed = RunDailyBackup::new(&fakes, &fakes, &fakes, &fakes).execute(&owner());
        assert!(matches!(failed, Err(AppError::BackupInvalid { .. })));
        assert_eq!(fakes.names.borrow().len(), 3, "the older valid copies stay");
    }

    #[test]
    fn damaged_copies_of_other_days_take_no_place_in_the_retention() {
        let folder = std::env::temp_dir().join("backups");
        let fakes = fakes(
            folder.to_str().unwrap(),
            &["memory-2026-12-14.db", "memory-2026-12-15.db"],
        );
        fakes
            .damaged
            .borrow_mut()
            .push(DailyBackupName::parse("memory-2026-12-15.db").unwrap());
        fakes
            .names
            .borrow_mut()
            .retain(|name| name.as_str() != "memory-2026-12-15.db");
        assert_eq!(run(&fakes), DailyBackupOutcome::Written { removed: 0 });
        assert_eq!(
            fakes.names.borrow().len(),
            2,
            "the valid copies are both kept"
        );
        assert_eq!(
            fakes.damaged.borrow().len(),
            1,
            "the damaged one is not deleted"
        );
    }
}
