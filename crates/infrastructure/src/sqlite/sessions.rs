//! Autosave bookkeeping per assistant session.

use rusqlite::{OptionalExtension, params};
use rustymem_application::{AppError, SessionRepository, SessionState};
use rustymem_domain::{SessionId, SessionProgress, Timestamp};

use super::{SqliteStore, corrupt, rows, storage};

const LOAD: &str = r"
SELECT transcript_offset, calls_since_save, reminders
FROM hook_sessions
WHERE session_id = ?1";

const SAVE: &str = r"
INSERT INTO hook_sessions (session_id, transcript_offset, calls_since_save, reminders, updated_at)
VALUES (?1, ?2, ?3, ?4, ?5)
ON CONFLICT (session_id) DO UPDATE
SET transcript_offset = excluded.transcript_offset,
    calls_since_save = excluded.calls_since_save,
    reminders = excluded.reminders,
    updated_at = excluded.updated_at
WHERE hook_sessions.transcript_offset = ?6
  AND hook_sessions.calls_since_save = ?7
  AND hook_sessions.reminders = ?8";

const PRUNE: &str = "DELETE FROM hook_sessions WHERE updated_at < ?1";

const ALL: &str = r"
SELECT session_id, transcript_offset, calls_since_save, reminders FROM hook_sessions";

impl SqliteStore {
    /// Reads every session row as `load` would, so a restored image whose counters this build
    /// cannot hold is refused before it is used.
    pub(super) fn check_sessions(&self) -> Result<(), AppError> {
        let mut statement = self.connection.prepare(ALL).map_err(storage)?;
        let mut found = statement.query([]).map_err(storage)?;
        while let Some(row) = found.next().map_err(storage)? {
            let id: String = row.get(0).map_err(storage)?;
            SessionId::new(&id)?;
            let offset: i64 = row.get(1).map_err(storage)?;
            u64::try_from(offset).map_err(|_| corrupt("transcript_offset"))?;
            rows::count(row, 2).map_err(storage)?;
            rows::count(row, 3).map_err(storage)?;
        }
        Ok(())
    }
}

impl SessionRepository for SqliteStore {
    fn load(&self, session: &SessionId) -> Result<SessionState, AppError> {
        let found = self
            .connection
            .query_row(LOAD, [session.as_str()], |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    rows::count(row, 1)?,
                    rows::count(row, 2)?,
                ))
            })
            .optional()
            .map_err(storage)?;
        let Some((offset, calls_since_save, reminders)) = found else {
            return Ok(SessionState::default());
        };
        Ok(SessionState {
            offset: u64::try_from(offset).map_err(|_| corrupt("transcript_offset"))?,
            progress: SessionProgress {
                calls_since_save,
                reminders,
            },
        })
    }

    fn save(
        &self,
        session: &SessionId,
        previous: &SessionState,
        next: &SessionState,
        now: Timestamp,
    ) -> Result<bool, AppError> {
        let offset = |state: &SessionState| {
            i64::try_from(state.offset).map_err(|_| corrupt("transcript_offset"))
        };
        let changed = self
            .connection
            .execute(
                SAVE,
                params![
                    session.as_str(),
                    offset(next)?,
                    next.progress.calls_since_save,
                    next.progress.reminders,
                    now.unix_seconds(),
                    offset(previous)?,
                    previous.progress.calls_since_save,
                    previous.progress.reminders,
                ],
            )
            .map_err(storage)?;
        Ok(changed == 1)
    }

    fn prune(&self, older_than: Timestamp) -> Result<u64, AppError> {
        let deleted = self
            .connection
            .execute(PRUNE, [older_than.unix_seconds()])
            .map_err(storage)?;
        u64::try_from(deleted).map_err(|_| corrupt("deleted rows"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(offset: u64) -> SessionState {
        SessionState {
            offset,
            progress: SessionProgress::default(),
        }
    }

    #[test]
    fn a_late_save_never_moves_the_cursor_back() {
        let store = SqliteStore::open_in_memory().unwrap();
        let session = SessionId::new("s1").unwrap();
        let now = Timestamp::from_unix_seconds(1);
        let start = store.load(&session).unwrap();
        // Two hooks read the same state; the one that reached 45 saves first.
        assert!(store.save(&session, &start, &at(45), now).unwrap());
        assert!(!store.save(&session, &start, &at(30), now).unwrap());
        assert_eq!(store.load(&session).unwrap().offset, 45);
        assert!(store.save(&session, &at(45), &at(60), now).unwrap());
        assert_eq!(store.load(&session).unwrap().offset, 60);
    }
}
