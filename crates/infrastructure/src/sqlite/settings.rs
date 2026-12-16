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
    // Applies stored values on top of the defaults; unknown keys from newer versions are kept aside.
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
            if let Ok(key) = SettingKey::parse(&key) {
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
