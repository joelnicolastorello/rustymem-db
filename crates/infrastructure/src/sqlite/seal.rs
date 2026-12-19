//! What the integrity seal covers (decision 0025), the seal itself, the chained log and the
//! approvals remembered for `approval-window`.

use std::fmt::Write;

use rusqlite::{OptionalExtension, params};
use rustymem_application::{AppError, SettingsRepository};
use rustymem_domain::{
    CommandLine, CredentialName, SECRET_LOG_KEEP, SecretAction, SecretUse, SettingKey, Timestamp,
};

use super::{SqliteStore, storage};

/// The settings that decide how secrets are released.
const SEALED_SETTINGS: [SettingKey; 4] = [
    SettingKey::RevealConfirm,
    SettingKey::Exec,
    SettingKey::ApprovalWindow,
    SettingKey::Mcp,
];

const CREDENTIALS: &str = r"
SELECT name, host, port, username, bound, host_keys FROM credentials ORDER BY name";

const GRANTS: &str = r"
SELECT credential, action, until FROM approval_grants ORDER BY credential, action";

const NEWEST_SEAL: &str = "SELECT seal FROM secret_uses ORDER BY id DESC LIMIT 1";

const LINKS: &str = r"
SELECT at, action, credential, command, outcome, seal FROM secret_uses ORDER BY id";

const INSERT_USE: &str = r"
INSERT INTO secret_uses (at, action, credential, command, outcome, seal)
VALUES (?1, ?2, ?3, ?4, ?5, ?6)";

const PRUNE: &str = r"
DELETE FROM secret_uses
WHERE id <= (SELECT id FROM secret_uses ORDER BY id DESC LIMIT 1 OFFSET ?1)";

const SEAL: &str = "SELECT seal FROM integrity WHERE id = 1";

const ANY_SEALED_USE: &str = "SELECT EXISTS (SELECT 1 FROM secret_uses WHERE seal IS NOT NULL)";

const FORGET_USE_SEALS: &str = "UPDATE secret_uses SET seal = NULL";

const PUT_SEAL: &str = r"
INSERT INTO integrity (id, seal) VALUES (1, ?1)
ON CONFLICT (id) DO UPDATE SET seal = excluded.seal";

const DROP_SEAL: &str = "DELETE FROM integrity";

const PUT_GRANT: &str = r"
INSERT INTO approval_grants (credential, action, until) VALUES (?1, ?2, ?3)
ON CONFLICT (credential, action) DO UPDATE SET until = excluded.until";

const COVERED: &str = r"
SELECT EXISTS (
    SELECT 1 FROM approval_grants WHERE credential = ?1 AND action = ?2 AND until > ?3
)";

/// One log entry as the chain covers it, with its stored seal.
pub struct LogLink {
    pub text: String,
    pub seal: Option<String>,
}

impl SqliteStore {
    /// The security state as one text, equal for equal states: the sealed settings, each
    /// credential's destination, binding and pinned keys, the remembered approvals and the seal
    /// of the newest log entry.
    pub fn security_state(&self) -> Result<String, AppError> {
        let settings = self.load()?;
        let mut text = String::from("rustymem-state-1\n");
        for key in SEALED_SETTINGS {
            let _ = writeln!(text, "{}={}", key.as_str(), settings.value_of(key));
        }
        text.push_str(&self.lines(CREDENTIALS, 6)?);
        text.push_str(&self.lines(GRANTS, 3)?);
        let newest = self.newest_log_seal()?.unwrap_or_else(|| "-".to_owned());
        let _ = writeln!(text, "log={newest}");
        Ok(text)
    }

    // Every row of a query as tab-separated text, a missing value as `-`.
    fn lines(&self, query: &str, columns: usize) -> Result<String, AppError> {
        let mut statement = self.connection.prepare_cached(query).map_err(storage)?;
        let rows = statement
            .query_map([], |row| {
                let mut fields = Vec::with_capacity(columns);
                for column in 0..columns {
                    let value: rusqlite::types::Value = row.get(column)?;
                    fields.push(shown(value));
                }
                Ok(fields.join("\t"))
            })
            .map_err(storage)?;
        let mut text = String::new();
        for row in rows {
            text.push_str(&row.map_err(storage)?);
            text.push('\n');
        }
        Ok(text)
    }

    /// The stored seal of the security state.
    pub fn stored_seal(&self) -> Result<Option<String>, AppError> {
        self.connection
            .query_row(SEAL, [], |row| row.get(0))
            .optional()
            .map_err(storage)
    }

    /// Stores the seal, or removes it.
    pub fn put_seal(&self, seal: Option<&str>) -> Result<(), AppError> {
        match seal {
            Some(seal) => self.connection.execute(PUT_SEAL, [seal]),
            None => self.connection.execute(DROP_SEAL, []),
        }
        .map(drop)
        .map_err(storage)
    }

    /// Whether any log entry carries a seal, so the database was sealed before.
    pub fn any_sealed_use(&self) -> Result<bool, AppError> {
        self.connection
            .query_row(ANY_SEALED_USE, [], |row| row.get(0))
            .map_err(storage)
    }

    /// Drops the seals of the log entries, when the seal is handed to a new build.
    pub fn forget_use_seals(&self) -> Result<(), AppError> {
        self.connection
            .execute(FORGET_USE_SEALS, [])
            .map(drop)
            .map_err(storage)
    }

    /// The seal of the newest log entry.
    pub fn newest_log_seal(&self) -> Result<Option<String>, AppError> {
        self.connection
            .query_row(NEWEST_SEAL, [], |row| row.get::<_, Option<String>>(0))
            .optional()
            .map(Option::flatten)
            .map_err(storage)
    }

    /// Every log entry, oldest first.
    pub fn log_links(&self) -> Result<Vec<LogLink>, AppError> {
        let mut statement = self.connection.prepare_cached(LINKS).map_err(storage)?;
        let rows = statement
            .query_map([], |row| {
                Ok(LogLink {
                    text: link_text(
                        row.get(0)?,
                        &row.get::<_, String>(1)?,
                        row.get::<_, Option<String>>(2)?.as_deref(),
                        row.get::<_, Option<String>>(3)?.as_deref(),
                        &row.get::<_, String>(4)?,
                    ),
                    seal: row.get(5)?,
                })
            })
            .map_err(storage)?;
        rows.map(|row| row.map_err(storage)).collect()
    }

    /// Adds a log entry with its seal and drops the oldest beyond the limit.
    pub fn record_use(&self, entry: &SecretUse, seal: Option<&str>) -> Result<(), AppError> {
        let request = &entry.request;
        self.connection
            .execute(
                INSERT_USE,
                params![
                    entry.at.unix_seconds(),
                    request.action.as_str(),
                    request.credential.as_ref().map(CredentialName::as_str),
                    request.command.as_ref().map(CommandLine::as_str),
                    entry.outcome.as_str(),
                    seal,
                ],
            )
            .map_err(storage)?;
        self.connection
            .execute(PRUNE, params![SECRET_LOG_KEEP])
            .map(drop)
            .map_err(storage)
    }

    /// Remembers an approval until `until`.
    pub fn put_grant(
        &self,
        credential: &CredentialName,
        action: SecretAction,
        until: Timestamp,
    ) -> Result<(), AppError> {
        self.connection
            .execute(
                PUT_GRANT,
                params![credential.as_str(), action.as_str(), until.unix_seconds()],
            )
            .map(drop)
            .map_err(storage)
    }

    /// Whether a remembered approval covers the action at `now`.
    pub fn grant_covers(
        &self,
        credential: &CredentialName,
        action: SecretAction,
        now: Timestamp,
    ) -> Result<bool, AppError> {
        self.connection
            .query_row(
                COVERED,
                params![credential.as_str(), action.as_str(), now.unix_seconds()],
                |row| row.get(0),
            )
            .map_err(storage)
    }

    /// Runs `operation` holding the write lock, inside the current transaction if there is one.
    pub fn atomically<T>(
        &self,
        operation: impl FnOnce() -> Result<T, AppError>,
    ) -> Result<T, AppError> {
        let (begin, commit, rollback) = if self.connection.is_autocommit() {
            ("BEGIN IMMEDIATE", "COMMIT", "ROLLBACK")
        } else {
            (
                "SAVEPOINT seal",
                "RELEASE seal",
                "ROLLBACK TO seal; RELEASE seal",
            )
        };
        self.connection.execute_batch(begin).map_err(storage)?;
        match operation() {
            Ok(value) => self
                .connection
                .execute_batch(commit)
                .map(|()| value)
                .map_err(storage),
            Err(error) => {
                self.connection.execute_batch(rollback).ok();
                Err(error)
            }
        }
    }
}

/// One log entry as text, the same whether it is being written or read back.
#[must_use]
pub fn use_text(entry: &SecretUse) -> String {
    let request = &entry.request;
    link_text(
        entry.at.unix_seconds(),
        request.action.as_str(),
        request.credential.as_ref().map(CredentialName::as_str),
        request.command.as_ref().map(CommandLine::as_str),
        entry.outcome.as_str(),
    )
}

// The fields of a log entry joined by tabs, a missing one as `-`.
fn link_text(
    at: i64,
    action: &str,
    credential: Option<&str>,
    command: Option<&str>,
    outcome: &str,
) -> String {
    format!(
        "{at}\t{action}\t{}\t{}\t{outcome}",
        credential.unwrap_or("-"),
        command.unwrap_or("-")
    )
}

// A column value as text; pinned keys are kept on one line.
fn shown(value: rusqlite::types::Value) -> String {
    use rusqlite::types::Value;
    match value {
        Value::Null => "-".to_owned(),
        Value::Integer(number) => number.to_string(),
        Value::Real(number) => number.to_string(),
        Value::Text(text) => text.replace('\n', ","),
        Value::Blob(bytes) => format!("{} bytes", bytes.len()),
    }
}
