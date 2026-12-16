//! Default locations.

use std::path::PathBuf;

use directories::ProjectDirs;

/// Database file in the platform data folder; `None` when the system has no home folder.
#[must_use]
pub fn default_database_path() -> Option<PathBuf> {
    ProjectDirs::from("", "", "rustymem-db").map(|dirs| dirs.data_dir().join("memory.db"))
}
