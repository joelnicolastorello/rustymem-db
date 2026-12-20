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
    /// database is looked at. A copy that another session wrote first counts as done; a name
    /// taken by anything that is not a backup is an error and is left alone.
    pub fn execute(&self, owner: &BackupOwner) -> Result<DailyBackupOutcome, AppError> {
        let policy = self.settings.load()?.backup;
        let BackupDir::Folder(folder) = &policy.dir else {
            return Ok(DailyBackupOutcome::Off);
        };
        let dir = PathBuf::from(folder).join(owner.as_str());
        let today = DailyBackupName::of_day(self.clock.now());
        let mut backups = self.folder.daily_backups(&dir)?;
        if backups.contains(&today) {
            return Ok(DailyBackupOutcome::AlreadyDone);
        }
        match self.database.copy_to(&dir.join(today.as_str())) {
            Err(AppError::AlreadyExists { .. })
                if self.folder.daily_backups(&dir)?.contains(&today) =>
            {
                return Ok(DailyBackupOutcome::AlreadyDone);
            }
            other => other?,
        }
        backups.push(today);
        let expired = expired_backups(backups, policy.keep);
        for name in &expired {
            self.folder.remove(&dir, name)?;
        }
        Ok(DailyBackupOutcome::Written {
            removed: u32::try_from(expired.len()).unwrap_or(u32::MAX),
        })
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
        fn restore(&self, _: &[u8]) -> Result<(), AppError> {
            Ok(())
        }
    }

    impl BackupFolder for Fakes {
        fn daily_backups(&self, _: &Path) -> Result<Vec<DailyBackupName>, AppError> {
            Ok(self.names.borrow().clone())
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
        fakes
            .names
            .borrow_mut()
            .push(DailyBackupName::parse("memory-2026-12-16.db").unwrap());
        assert_eq!(run(&fakes), DailyBackupOutcome::AlreadyDone);
        assert_eq!(fakes.copies.borrow().len(), 1);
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
}
