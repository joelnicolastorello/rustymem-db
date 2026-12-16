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
    updated_at = excluded.updated_at";

const PRUNE: &str = "DELETE FROM hook_sessions WHERE updated_at < ?1";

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
        state: &SessionState,
        now: Timestamp,
    ) -> Result<(), AppError> {
        let offset = i64::try_from(state.offset).map_err(|_| corrupt("transcript_offset"))?;
        self.connection
            .execute(
                SAVE,
                params![
                    session.as_str(),
                    offset,
                    state.progress.calls_since_save,
                    state.progress.reminders,
                    now.unix_seconds(),
                ],
            )
            .map(drop)
            .map_err(storage)
    }

    fn prune(&self, older_than: Timestamp) -> Result<u64, AppError> {
        let deleted = self
            .connection
            .execute(PRUNE, [older_than.unix_seconds()])
            .map_err(storage)?;
        u64::try_from(deleted).map_err(|_| corrupt("deleted rows"))
    }
}
