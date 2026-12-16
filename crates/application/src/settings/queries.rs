//! Settings reads.

use rustymem_domain::Settings;

use crate::error::AppError;
use crate::ports::SettingsRepository;

/// Reads the settings.
pub struct SettingsQuery<'a> {
    settings: &'a dyn SettingsRepository,
}

impl<'a> SettingsQuery<'a> {
    /// Wires the query.
    #[must_use]
    pub fn new(settings: &'a dyn SettingsRepository) -> Self {
        Self { settings }
    }

    /// Current settings.
    pub fn load(&self) -> Result<Settings, AppError> {
        self.settings.load()
    }
}
