//! Use case: change one setting.

use rustymem_domain::{SettingKey, Settings};

use crate::error::AppError;
use crate::ports::SettingsRepository;

/// Validates and saves one setting.
pub struct ChangeSetting<'a> {
    settings: &'a dyn SettingsRepository,
}

impl<'a> ChangeSetting<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(settings: &'a dyn SettingsRepository) -> Self {
        Self { settings }
    }

    /// Parses the key and value, then saves them.
    pub fn execute(&self, key: &str, value: &str) -> Result<Settings, AppError> {
        let key = SettingKey::parse(key)?;
        let changed = self.settings.load()?.with(key, value)?;
        self.settings.store(key, &changed)?;
        Ok(changed)
    }
}
