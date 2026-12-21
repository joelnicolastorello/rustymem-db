//! Settings storage as key and value pairs.

use rusqlite::params;
use rustymem_application::{AppError, SettingsRepository};
use rustymem_domain::{SettingKey, Settings};

use super::{SqliteStore, storage};

const LOAD: &str = "SELECT key, value FROM settings ORDER BY key";

const STORE: &str = r"
INSERT INTO settings (key, value)
VALUES (?1, ?2)
ON CONFLICT (key) DO UPDATE SET value = excluded.value";

impl SettingsRepository for SqliteStore {
    // Applies stored values on top of the defaults; only exact names count, and unknown keys
    // (from newer versions, or a name with spaces around it) are kept aside, never applied.
    fn load(&self) -> Result<Settings, AppError> {
        let mut statement = self.connection.prepare_cached(LOAD).map_err(storage)?;
        let pairs = statement
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })
            .map_err(storage)?;
        let mut settings = Settings::default();
        for pair in pairs {
            let (key, value) = pair.map_err(storage)?;
            if let Some(key) = SettingKey::from_stored(&key) {
                settings = settings.with(key, &value)?;
            }
        }
        Ok(settings)
    }

    fn store(&self, key: SettingKey, settings: &Settings) -> Result<(), AppError> {
        self.connection
            .execute(STORE, params![key.as_str(), settings.value_of(key)])
            .map(drop)
            .map_err(storage)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_with_spaces_around_it_is_never_applied() {
        let store = SqliteStore::open_in_memory().unwrap();
        let variant = "INSERT INTO settings (key, value) VALUES ('mcp ', 'on')";
        assert!(
            store.connection.execute(variant, []).is_err(),
            "new rows need the exact name"
        );
        // A row written outside rustymem, before the trigger existed.
        store
            .connection
            .execute_batch("DROP TRIGGER settings_keys_are_exact")
            .unwrap();
        store.connection.execute(variant, []).unwrap();
        let off = Settings::default().with(SettingKey::Mcp, "off").unwrap();
        store.store(SettingKey::Mcp, &off).unwrap();
        assert!(!store.load().unwrap().mcp, "the canonical row decides");
        assert!(SettingKey::is_variant("mcp "));
        assert!(!SettingKey::is_variant("mcp"));
        assert!(!SettingKey::is_variant("future-key"));
    }
}
