//! Use case: decide at a moment of the session whether to remind the assistant to save.

use std::path::PathBuf;

use rustymem_domain::{AutosaveDecision, Moment, SessionId};

use crate::error::AppError;
use crate::ports::{Clock, SessionRepository, SettingsRepository, TranscriptReader};
use crate::views::SessionState;

/// What the hook receives.
#[derive(Debug, Clone)]
pub struct ObserveInput {
    pub session_id: String,
    pub transcript: PathBuf,
    pub moment: Moment,
}

/// Reads new transcript activity, updates the session and applies the autosave policy.
pub struct ObserveTranscript<'a> {
    sessions: &'a dyn SessionRepository,
    transcripts: &'a dyn TranscriptReader,
    settings: &'a dyn SettingsRepository,
    clock: &'a dyn Clock,
}

impl<'a> ObserveTranscript<'a> {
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

    /// Returns whether to remind, after saving the new session state. When another hook of the
    /// same session saved first, reads again from its state; after a few tries it is a conflict,
    /// which the hook reports on standard error while keeping its own output.
    pub fn execute(&self, input: &ObserveInput) -> Result<AutosaveDecision, AppError> {
        let session = SessionId::new(&input.session_id)?;
        let policy = self.settings.load()?.autosave;
        for _ in 0..SAVE_TRIES {
            let state = self.sessions.load(&session)?;
            let delta = self
                .transcripts
                .read_since(&input.transcript, state.offset)?;
            let mut progress = state.progress.record(delta.activity);
            let decision = policy.decide(progress, input.moment);
            if decision == AutosaveDecision::Remind {
                progress = progress.reminded();
            }
            let next = SessionState {
                offset: delta.next_offset,
                progress,
            };
            if self
                .sessions
                .save(&session, &state, &next, self.clock.now())?
            {
                return Ok(decision);
            }
        }
        Err(AppError::Conflict)
    }
}

/// How many times a hook reads again after another hook of its session saved first.
const SAVE_TRIES: u32 = 3;

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::Path;

    use rustymem_domain::{Activity, SessionProgress, SettingKey, Settings, Timestamp, ToolCall};

    use super::*;
    use crate::views::TranscriptDelta;

    struct Fakes {
        state: RefCell<SessionState>,
        delta: TranscriptDelta,
        busy: bool,
    }

    impl SessionRepository for Fakes {
        fn load(&self, _: &SessionId) -> Result<SessionState, AppError> {
            Ok(*self.state.borrow())
        }
        fn save(
            &self,
            _: &SessionId,
            previous: &SessionState,
            next: &SessionState,
            _: Timestamp,
        ) -> Result<bool, AppError> {
            if self.busy || *self.state.borrow() != *previous {
                return Ok(false);
            }
            *self.state.borrow_mut() = *next;
            Ok(true)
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
            sum.with_call(ToolCall {
                name: "Bash",
                command: Some(command),
                confirmed: true,
            })
        })
    }

    fn run(fakes: &Fakes) -> AutosaveDecision {
        run_at(fakes, Moment::PromptSubmitted)
    }

    fn run_at(fakes: &Fakes, moment: Moment) -> AutosaveDecision {
        let input = ObserveInput {
            session_id: "s-1".to_owned(),
            transcript: PathBuf::from("/tmp/t.jsonl"),
            moment,
        };
        ObserveTranscript::new(fakes, fakes, fakes, fakes)
            .execute(&input)
            .unwrap()
    }

    #[test]
    fn a_session_another_hook_keeps_saving_is_a_conflict_not_silence() {
        let fakes = Fakes {
            state: RefCell::new(SessionState::default()),
            delta: TranscriptDelta {
                activity: calls(&["make"]),
                next_offset: 10,
            },
            busy: true,
        };
        let input = ObserveInput {
            session_id: "s-1".to_owned(),
            transcript: PathBuf::from("/tmp/t.jsonl"),
            moment: Moment::PromptSubmitted,
        };
        let outcome = ObserveTranscript::new(&fakes, &fakes, &fakes, &fakes).execute(&input);
        assert!(matches!(outcome, Err(AppError::Conflict)));
    }

    #[test]
    fn reminds_after_enough_calls_and_saves_the_offset() {
        let fakes = Fakes {
            state: RefCell::new(SessionState::default()),
            delta: TranscriptDelta {
                activity: calls(&["make"; 30]),
                next_offset: 900,
            },
            busy: false,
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
                activity: calls(&["rustymem add x -t y -d z", "make"]),
                next_offset: 10,
            },
            busy: false,
        };
        assert_eq!(run(&fakes), AutosaveDecision::Continue);
    }

    #[test]
    fn the_end_of_a_turn_only_counts() {
        let fakes = Fakes {
            state: RefCell::new(SessionState::default()),
            delta: TranscriptDelta {
                activity: calls(&["make"; 30]),
                next_offset: 5,
            },
            busy: false,
        };
        assert_eq!(
            run_at(&fakes, Moment::TurnEnded),
            AutosaveDecision::Continue
        );
        assert_eq!(fakes.state.borrow().progress.calls_since_save, 30);
        assert_eq!(fakes.state.borrow().progress.reminders, 0);
    }

    #[test]
    fn a_compaction_reminds_after_little_work_and_a_prompt_does_not() {
        let little = || Fakes {
            state: RefCell::new(SessionState::default()),
            delta: TranscriptDelta {
                activity: calls(&["make"; 2]),
                next_offset: 5,
            },
            busy: false,
        };
        assert_eq!(
            run_at(&little(), Moment::PromptSubmitted),
            AutosaveDecision::Continue
        );
        assert_eq!(
            run_at(&little(), Moment::Compacted),
            AutosaveDecision::Remind
        );
    }
}
