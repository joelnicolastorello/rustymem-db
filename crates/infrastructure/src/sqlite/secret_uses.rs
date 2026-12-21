//! The log of requests for secrets.

use rusqlite::{Row, params};
use rustymem_application::{AppError, SecretUseLog};
use rustymem_domain::{
    CommandLine, CredentialName, ResultLimit, SECRET_LOG_KEEP, SecretAction, SecretOutcome,
    SecretRequest, SecretUse, Timestamp,
};

use super::{SqliteStore, storage};

const INSERT: &str = r"
INSERT INTO secret_uses (at, action, credential, command, outcome)
VALUES (?1, ?2, ?3, ?4, ?5)";

const PRUNE: &str = r"
DELETE FROM secret_uses
WHERE id <= (SELECT id FROM secret_uses ORDER BY id DESC LIMIT 1 OFFSET ?1)";

const RECENT: &str = r"
SELECT at, action, credential, command, outcome
FROM secret_uses
ORDER BY id DESC
LIMIT ?1";

impl SecretUseLog for SqliteStore {
    // Adds the entry and drops the oldest beyond the limit, in one transaction.
    fn record(&self, entry: &SecretUse) -> Result<(), AppError> {
        let transaction = self.connection.unchecked_transaction().map_err(storage)?;
        transaction
            .execute(
                INSERT,
                params![
                    entry.at.unix_seconds(),
                    entry.request.action.as_str(),
                    entry
                        .request
                        .credential
                        .as_ref()
                        .map(CredentialName::as_str),
                    entry.request.command.as_ref().map(CommandLine::as_str),
                    entry.outcome.as_str(),
                ],
            )
            .map_err(storage)?;
        transaction
            .execute(PRUNE, params![SECRET_LOG_KEEP])
            .map_err(storage)?;
        transaction.commit().map_err(storage)
    }

    fn recent(&self, limit: ResultLimit) -> Result<Vec<SecretUse>, AppError> {
        let mut statement = self.connection.prepare_cached(RECENT).map_err(storage)?;
        let rows = statement
            .query_map(params![limit.get()], raw_use)
            .map_err(storage)?;
        rows.map(|row| row.map_err(storage).and_then(into_use))
            .collect()
    }
}

const ALL: &str = "SELECT at, action, credential, command, outcome FROM secret_uses";

impl SqliteStore {
    /// Reads every log row through the domain rules, so a restored image with an entry this
    /// build cannot show is refused before it is used.
    pub(super) fn check_secret_uses(&self) -> Result<(), AppError> {
        let mut statement = self.connection.prepare(ALL).map_err(storage)?;
        let rows = statement.query_map([], raw_use).map_err(storage)?;
        for row in rows {
            into_use(row.map_err(storage)?)?;
        }
        Ok(())
    }
}

/// The columns of one row, as stored.
type RawUse = (i64, String, Option<String>, Option<String>, String);

// Reads the columns of one row.
fn raw_use(row: &Row<'_>) -> rusqlite::Result<RawUse> {
    Ok((
        row.get(0)?,
        row.get(1)?,
        row.get(2)?,
        row.get(3)?,
        row.get(4)?,
    ))
}

// Checks the stored values with the domain rules.
fn into_use((at, action, credential, command, outcome): RawUse) -> Result<SecretUse, AppError> {
    Ok(SecretUse {
        at: Timestamp::from_unix_seconds(at),
        request: SecretRequest {
            action: SecretAction::parse(&action)?,
            credential: credential.as_deref().map(CredentialName::new).transpose()?,
            command: command.as_deref().map(CommandLine::from_text),
        },
        outcome: SecretOutcome::parse(&outcome)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(second: i64) -> SecretUse {
        SecretUse {
            at: Timestamp::from_unix_seconds(second),
            request: SecretRequest {
                action: SecretAction::Exec,
                credential: Some(CredentialName::new("box").unwrap()),
                command: Some(CommandLine::from_text("/usr/bin/psql -h db")),
            },
            outcome: SecretOutcome::Approved,
        }
    }

    #[test]
    fn entries_come_back_newest_first_and_the_oldest_are_dropped() {
        let store = SqliteStore::open_in_memory().unwrap();
        let total = i64::from(SECRET_LOG_KEEP) + 5;
        for second in 1..=total {
            store.record(&entry(second)).unwrap();
        }
        let kept: i64 = store
            .connection
            .query_row("SELECT count(*) FROM secret_uses", [], |row| row.get(0))
            .unwrap();
        assert_eq!(kept, i64::from(SECRET_LOG_KEEP));
        let recent = store.recent(ResultLimit::new(2).unwrap()).unwrap();
        assert_eq!(recent, [entry(total), entry(total - 1)]);
    }
}
