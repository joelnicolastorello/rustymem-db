//! Backup use cases: a copy on request and the automatic daily copy.

mod copy;
mod daily;

pub use copy::BackupDatabase;
pub use daily::{DailyBackupOutcome, RunDailyBackup};
