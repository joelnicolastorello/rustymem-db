//! Use case: decide at each stop whether to remind the assistant to save.

use std::path::PathBuf;

use rustymem_domain::{AutosaveDecision, SessionId, StopState};

use crate::error::AppError;
use crate::ports::{Clock, SessionRepository, SettingsRepository, TranscriptReader};
use crate::views::SessionState;

/// What the stop hook receives.
#[derive(Debug, Clone)]
pub struct StopInput {
    pub session_id: String,
    pub transcript: PathBuf,
    pub stop: StopState,
}

/// Reads new transcript activity, updates the session and applies the autosave policy.
pub struct ObserveStop<'a> {
    sessions: &'a dyn SessionRepository,
    transcripts: &'a dyn TranscriptReader,
    settings: &'a dyn SettingsRepository,
    clock: &'a dyn Clock,
}

impl<'a> ObserveStop<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        sessions: &'a dyn SessionRepository,
        transcripts: &'a dyn TranscriptReader,
        settings: &'a dyn SettingsRepository,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            sessions,
            transcripts,
            settings,
            clock,
        }
    }

    /// Returns whether to remind, after saving the new session state.
    pub fn execute(&self, input: &StopInput) -> Result<AutosaveDecision, AppError> {
        let session = SessionId::new(&input.session_id)?;
        let policy = self.settings.load()?.autosave;
        let state = self.sessions.load(&session)?;
        let delta = self
            .transcripts
            .read_since(&input.transcript, state.offset)?;
        let mut progress = state.progress.record(delta.activity);
        let decision = policy.decide(progress, input.stop);
        if decision == AutosaveDecision::Remind {
            progress = progress.reminded();
        }
        let next = SessionState {
            offset: delta.next_offset,
            progress,
        };
        self.sessions.save(&session, &next, self.clock.now())?;
        Ok(decision)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use rustymem_domain::{Activity, SessionProgress, SettingKey, Settings, Timestamp};

    use super::*;
    use crate::views::TranscriptDelta;

    struct Fakes {
        state: RefCell<SessionState>,
        delta: TranscriptDelta,
    }

    impl SessionRepository for Fakes {
        fn load(&self, _: &SessionId) -> Result<SessionState, AppError> {
            Ok(*self.state.borrow())
        }
        fn save(&self, _: &SessionId, state: &SessionState, _: Timestamp) -> Result<(), AppError> {
            *self.state.borrow_mut() = *state;
            Ok(())
        }
        fn prune(&self, _: Timestamp) -> Result<u64, AppError> {
            Ok(0)
        }
    }

    impl TranscriptReader for Fakes {
        fn read_since(&self, _: &Path, _: u64) -> Result<TranscriptDelta, AppError> {
            Ok(self.delta)
        }
    }

    impl SettingsRepository for Fakes {
        fn load(&self) -> Result<Settings, AppError> {
            Ok(Settings::default())
        }
        fn store(&self, _: SettingKey, _: &Settings) -> Result<(), AppError> {
            Ok(())
        }
    }

    impl Clock for Fakes {
        fn now(&self) -> Timestamp {
            Timestamp::from_unix_seconds(1)
        }
    }

    fn calls(commands: &[&str]) -> Activity {
        commands.iter().fold(Activity::default(), |sum, command| {
            sum.with_call(Some(command))
        })
    }

    fn run(fakes: &Fakes) -> AutosaveDecision {
        let input = StopInput {
            session_id: "s-1".to_owned(),
            transcript: PathBuf::from("/tmp/t.jsonl"),
            stop: StopState::Fresh,
        };
        ObserveStop::new(fakes, fakes, fakes, fakes)
            .execute(&input)
            .unwrap()
    }

    #[test]
    fn reminds_after_enough_calls_and_saves_the_offset() {
        let fakes = Fakes {
            state: RefCell::new(SessionState::default()),
            delta: TranscriptDelta {
                activity: calls(&["ls"; 30]),
                next_offset: 900,
            },
        };
        assert_eq!(run(&fakes), AutosaveDecision::Remind);
        let saved = *fakes.state.borrow();
        assert_eq!(saved.offset, 900);
        assert_eq!(
            saved.progress,
            SessionProgress {
                calls_since_save: 0,
                reminders: 1
            }
        );
    }

    #[test]
    fn a_memory_write_avoids_the_reminder() {
        let fakes = Fakes {
            state: RefCell::new(SessionState::default()),
            delta: TranscriptDelta {
                activity: calls(&["rustymem add x -t y -d z", "ls"]),
                next_offset: 10,
            },
        };
        assert_eq!(run(&fakes), AutosaveDecision::Continue);
    }
}
