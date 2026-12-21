//! Rules that decide when to remind the assistant to save what it learned.

use crate::error::{DomainError, Field, Reason, parse_in_range};
use crate::shell::{is_memory_save, is_read_only};

const SESSION_ID_MAX: usize = 128;
const WORK_TOOLS: [&str; 4] = ["Edit", "Write", "MultiEdit", "NotebookEdit"];

/// Whether autosave reminders are given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutosaveMode {
    Off,
    On,
}

impl AutosaveMode {
    /// Parses `on` or `off`.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value.trim() {
            "on" => Ok(Self::On),
            "off" => Ok(Self::Off),
            _ => Err(DomainError::new(Field::SettingValue, Reason::Unknown)),
        }
    }

    /// The mode name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::On => "on",
            Self::Off => "off",
        }
    }
}

/// Work calls without saving before a reminder, from 5 to 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReminderThreshold(u32);

impl ReminderThreshold {
    /// Parses and checks the threshold.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        parse_in_range(raw, Field::SettingValue, 5, 1000).map(Self)
    }

    /// The number of work calls.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// Most reminders in one session, from 0 to 20.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReminderLimit(u32);

impl ReminderLimit {
    /// Parses and checks the limit.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        parse_in_range(raw, Field::SettingValue, 0, 20).map(Self)
    }

    /// The number of reminders.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

/// When the assistant is reminded to save.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AutosavePolicy {
    pub mode: AutosaveMode,
    pub threshold: ReminderThreshold,
    pub limit: ReminderLimit,
}

impl Default for AutosavePolicy {
    // On, after 15 work calls without saving, at most three times per session.
    fn default() -> Self {
        Self {
            mode: AutosaveMode::On,
            threshold: ReminderThreshold(15),
            limit: ReminderLimit(3),
        }
    }
}

/// Identifier of an assistant session, as the hook receives it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SessionId(String);

impl SessionId {
    /// Validates a session identifier.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        if value.is_empty() {
            return Err(DomainError::new(Field::SessionId, Reason::Empty));
        }
        if value.len() > SESSION_ID_MAX {
            return Err(DomainError::new(
                Field::SessionId,
                Reason::TooLong {
                    max: SESSION_ID_MAX,
                },
            ));
        }
        if !value
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        {
            return Err(DomainError::new(Field::SessionId, Reason::BadCharacter));
        }
        Ok(Self(value.to_owned()))
    }

    /// The identifier as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One tool call read from the transcript.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolCall<'a> {
    pub name: &'a str,
    pub command: Option<&'a str>,
    /// Its result came back without an error; only a confirmed save resets the count.
    pub confirmed: bool,
}

impl ToolCall<'_> {
    /// Whether the call saves a memory, so its result decides whether the count starts over.
    #[must_use]
    pub fn saves_memory(&self) -> bool {
        self.command.is_some_and(is_memory_save)
    }

    /// Work is an edit tool or a shell command that is not read-only; looking is not work.
    fn is_work(&self) -> bool {
        WORK_TOOLS.contains(&self.name)
            || (self.name == "Bash" && self.command.is_some_and(|command| !is_read_only(command)))
    }
}

/// Work calls of a stretch of transcript, as the autosave policy counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Activity {
    calls: u32,
    calls_after_save: Option<u32>,
}

impl Activity {
    /// Adds one tool call; only work calls and saves change the count.
    #[must_use]
    pub fn with_call(self, call: ToolCall<'_>) -> Self {
        let work = u32::from(call.is_work());
        let calls_after_save = if call.confirmed && call.saves_memory() {
            Some(0)
        } else {
            self.calls_after_save
                .map(|after| after.saturating_add(work))
        };
        Self {
            calls: self.calls.saturating_add(work),
            calls_after_save,
        }
    }

    /// Every work call of the stretch.
    #[must_use]
    pub const fn calls(self) -> u32 {
        self.calls
    }

    /// Work calls after the last memory save of the stretch; `None` when nothing was saved.
    #[must_use]
    pub const fn calls_after_save(self) -> Option<u32> {
        self.calls_after_save
    }
}

/// Activity of one session since its last save or reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionProgress {
    pub calls_since_save: u32,
    pub reminders: u32,
}

impl SessionProgress {
    /// Adds the tool calls read from the transcript; after a save only later calls count.
    #[must_use]
    pub const fn record(self, activity: Activity) -> Self {
        let calls_since_save = match activity.calls_after_save {
            Some(after) => after,
            None => self.calls_since_save.saturating_add(activity.calls),
        };
        Self {
            calls_since_save,
            reminders: self.reminders,
        }
    }

    /// Notes that a reminder was given.
    #[must_use]
    pub const fn reminded(self) -> Self {
        Self {
            calls_since_save: 0,
            reminders: self.reminders.saturating_add(1),
        }
    }
}

/// The point of the session where the policy is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Moment {
    TurnEnded,
    PromptSubmitted,
    Compacted,
}

/// What the hook does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutosaveDecision {
    Remind,
    Continue,
}

impl AutosavePolicy {
    /// Decides whether this moment deserves a reminder; the end of a turn never does.
    #[must_use]
    pub const fn decide(&self, progress: SessionProgress, moment: Moment) -> AutosaveDecision {
        if matches!(self.mode, AutosaveMode::Off) || progress.reminders >= self.limit.0 {
            return AutosaveDecision::Continue;
        }
        let due = match moment {
            Moment::TurnEnded => false,
            Moment::PromptSubmitted => progress.calls_since_save >= self.threshold.0,
            Moment::Compacted => progress.calls_since_save > 0,
        };
        if due {
            AutosaveDecision::Remind
        } else {
            AutosaveDecision::Continue
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn progress(calls: u32, reminders: u32) -> SessionProgress {
        SessionProgress {
            calls_since_save: calls,
            reminders,
        }
    }

    fn bash(command: &str) -> ToolCall<'_> {
        ToolCall {
            name: "Bash",
            command: Some(command),
            confirmed: true,
        }
    }

    fn activity(commands: &[&str]) -> Activity {
        commands.iter().fold(Activity::default(), |sum, command| {
            sum.with_call(bash(command))
        })
    }

    #[test]
    fn a_save_whose_result_failed_does_not_reset_the_count() {
        let failed = ToolCall {
            name: "Bash",
            command: Some("rustymem add note -t work -d x -b y"),
            confirmed: false,
        };
        let after = activity(&["cargo build"]).with_call(failed);
        assert_eq!(after.calls_after_save(), None);
        let saved =
            activity(&["cargo build"]).with_call(bash("rustymem add note -t work -d x -b y"));
        assert_eq!(saved.calls_after_save(), Some(0));
    }

    #[test]
    fn only_work_calls_are_counted() {
        let edit = ToolCall {
            name: "Edit",
            command: None,
            confirmed: true,
        };
        let read = ToolCall {
            name: "Read",
            command: None,
            confirmed: true,
        };
        let grep = ToolCall {
            name: "mcp__x__grep",
            command: Some("rm -rf x"),
            confirmed: true,
        };
        let unnamed = ToolCall {
            name: "",
            command: Some("cargo build"),
            confirmed: true,
        };
        let sum = [
            edit,
            read,
            grep,
            unnamed,
            bash("ls -la"),
            bash("cargo build"),
        ]
        .into_iter()
        .fold(Activity::default(), Activity::with_call);
        assert_eq!(sum.calls(), 2);
    }

    #[test]
    fn decides_by_moment() {
        let policy = AutosavePolicy::default();
        let remind = AutosaveDecision::Remind;
        let skip = AutosaveDecision::Continue;
        assert_eq!(policy.decide(progress(99, 0), Moment::TurnEnded), skip);
        assert_eq!(
            policy.decide(progress(15, 0), Moment::PromptSubmitted),
            remind
        );
        assert_eq!(
            policy.decide(progress(14, 0), Moment::PromptSubmitted),
            skip
        );
        assert_eq!(policy.decide(progress(1, 0), Moment::Compacted), remind);
        assert_eq!(policy.decide(progress(0, 0), Moment::Compacted), skip);
        assert_eq!(
            policy.decide(progress(99, 3), Moment::PromptSubmitted),
            skip
        );
        let off = AutosavePolicy {
            mode: AutosaveMode::Off,
            ..policy
        };
        assert_eq!(off.decide(progress(99, 0), Moment::Compacted), skip);
    }

    #[test]
    fn only_calls_after_the_last_save_count() {
        let busy = activity(&["cargo build"; 3]);
        assert_eq!(progress(10, 0).record(busy), progress(13, 0));
        let early_save = activity(&["rustymem add x -t y -d z", "make", "make"]);
        assert_eq!(progress(10, 0).record(early_save), progress(2, 0));
        let late_save = activity(&["make", "rustymem append x more"]);
        assert_eq!(progress(10, 1).record(late_save), progress(0, 1));
        assert_eq!(progress(30, 1).reminded(), progress(0, 2));
        let looking = activity(&["rustymem add x -t y -d z", "ls", "git status"]);
        assert_eq!(progress(10, 0).record(looking), progress(0, 0));
    }

    #[test]
    fn session_ids_are_checked() {
        assert!(SessionId::new("8c39297b-cfa6-4bef").is_ok());
        assert_eq!(
            SessionId::new("../x").unwrap_err().reason,
            Reason::BadCharacter
        );
    }
}
