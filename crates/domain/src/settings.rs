//! User settings with their defaults.

use crate::autosave::{AutosaveMode, AutosavePolicy, ReminderLimit, ReminderThreshold};
use crate::error::{DomainError, Field, Reason, parse_in_range};

/// Name of a setting.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingKey {
    Autosave,
    AutosaveThreshold,
    AutosaveLimit,
    IndexBudget,
}

impl SettingKey {
    /// Every setting, in display order.
    pub const ALL: [Self; 4] = [
        Self::Autosave,
        Self::AutosaveThreshold,
        Self::AutosaveLimit,
        Self::IndexBudget,
    ];

    /// Parses a setting name.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        Self::ALL
            .into_iter()
            .find(|key| key.as_str() == value.trim())
            .ok_or(DomainError::new(Field::SettingKey, Reason::Unknown))
    }

    /// The setting name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Autosave => "autosave",
            Self::AutosaveThreshold => "autosave-threshold",
            Self::AutosaveLimit => "autosave-limit",
            Self::IndexBudget => "index-budget",
        }
    }
}

/// Most characters printed at session start, from 500 to 9000.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IndexBudget(u32);

impl IndexBudget {
    /// Parses and checks the budget.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        parse_in_range(raw, Field::SettingValue, 500, 9000).map(Self)
    }

    /// The number of characters.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Every setting with its current value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub autosave: AutosavePolicy,
    pub index_budget: IndexBudget,
}

impl Default for Settings {
    // Autosave on and a 3000-character index, about 800 tokens.
    fn default() -> Self {
        Self {
            autosave: AutosavePolicy::default(),
            index_budget: IndexBudget(3000),
        }
    }
}

impl Settings {
    /// Returns a copy with one setting changed from its text form.
    pub fn with(&self, key: SettingKey, raw: &str) -> Result<Self, DomainError> {
        let mut changed = *self;
        match key {
            SettingKey::Autosave => changed.autosave.mode = AutosaveMode::parse(raw)?,
            SettingKey::AutosaveThreshold => {
                changed.autosave.threshold = ReminderThreshold::parse(raw)?;
            }
            SettingKey::AutosaveLimit => changed.autosave.limit = ReminderLimit::parse(raw)?,
            SettingKey::IndexBudget => changed.index_budget = IndexBudget::parse(raw)?,
        }
        Ok(changed)
    }

    /// The text form of one setting.
    #[must_use]
    pub fn value_of(&self, key: SettingKey) -> String {
        match key {
            SettingKey::Autosave => self.autosave.mode.as_str().to_owned(),
            SettingKey::AutosaveThreshold => self.autosave.threshold.get().to_string(),
            SettingKey::AutosaveLimit => self.autosave.limit.get().to_string(),
            SettingKey::IndexBudget => self.index_budget.get().to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_change_by_name_and_round_trip() {
        let settings = Settings::default();
        let changed = settings
            .with(SettingKey::parse("autosave").unwrap(), "off")
            .unwrap();
        assert_eq!(changed.value_of(SettingKey::Autosave), "off");
        for key in SettingKey::ALL {
            let value = settings.value_of(key);
            assert_eq!(settings.with(key, &value).unwrap(), settings);
        }
        assert!(settings.with(SettingKey::IndexBudget, "10").is_err());
        assert!(SettingKey::parse("colour").is_err());
    }
}
