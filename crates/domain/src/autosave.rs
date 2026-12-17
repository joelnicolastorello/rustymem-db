//! Rules that decide when to remind the assistant to save what it learned.

use crate::error::{DomainError, Field, Reason, parse_in_range};

const SESSION_ID_MAX: usize = 128;
const PROGRAM_NAMES: [&str; 2] = ["rustymem", "rustymem.exe"];
const SEGMENT_BREAKS: [char; 7] = ['\n', ';', '&', '|', '(', ')', '`'];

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

/// Tool calls without saving before a reminder, from 5 to 1000.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ReminderThreshold(u32);

impl ReminderThreshold {
    /// Parses and checks the threshold.
    pub fn parse(raw: &str) -> Result<Self, DomainError> {
        parse_in_range(raw, Field::SettingValue, 5, 1000).map(Self)
    }

    /// The number of tool calls.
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
    // On, after 25 tool calls without saving, at most twice per session.
    fn default() -> Self {
        Self {
            mode: AutosaveMode::On,
            threshold: ReminderThreshold(25),
            limit: ReminderLimit(2),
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

/// Tool calls of a stretch of transcript, as the autosave policy counts them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Activity {
    calls: u32,
    calls_after_save: Option<u32>,
}

impl Activity {
    /// Adds one tool call; `command` is its shell command, when it has one.
    #[must_use]
    pub fn with_call(self, command: Option<&str>) -> Self {
        let calls_after_save = if command.is_some_and(is_memory_save) {
            Some(0)
        } else {
            self.calls_after_save.map(|after| after.saturating_add(1))
        };
        Self {
            calls: self.calls.saturating_add(1),
            calls_after_save,
        }
    }

    /// Every tool call of the stretch.
    #[must_use]
    pub const fn calls(self) -> u32 {
        self.calls
    }

    /// Tool calls after the last memory save of the stretch; `None` when nothing was saved.
    #[must_use]
    pub const fn calls_after_save(self) -> Option<u32> {
        self.calls_after_save
    }
}

/// Whether a shell command runs `rustymem` with a subcommand that saves knowledge.
fn is_memory_save(command: &str) -> bool {
    command.split(SEGMENT_BREAKS).any(segment_saves)
}

/// Whether one simple command is `rustymem` saving: `add`, `append`, `edit`, `cred add`, or
/// `import` without `--dry-run`; reads, removals and settings do not count.
fn segment_saves(segment: &str) -> bool {
    let words: Vec<&str> = segment
        .split_whitespace()
        .map(|word| word.trim_matches(['"', '\'']))
        .filter(|word| !word.is_empty())
        .skip_while(|word| is_assignment(word))
        .collect();
    let Some((program, arguments)) = words.split_first() else {
        return false;
    };
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    if !PROGRAM_NAMES.contains(&name) {
        return false;
    }
    let rest = skip_global_options(arguments);
    match rest.split_first() {
        Some((&("add" | "append" | "edit"), _)) => true,
        Some((&"import", options)) => !options.contains(&"--dry-run"),
        Some((&"cred", options)) => options.first() == Some(&"add"),
        _ => false,
    }
}

/// Drops `--json` and `--db FILE` from the front of the arguments.
fn skip_global_options<'a, 'b>(mut arguments: &'b [&'a str]) -> &'b [&'a str] {
    loop {
        arguments = match arguments {
            [first, rest @ ..] if *first == "--json" || first.starts_with("--db=") => rest,
            [first, _, rest @ ..] if *first == "--db" => rest,
            _ => return arguments,
        };
    }
}

/// Whether a word is an environment assignment such as `NAME=value`.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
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

/// Whether the assistant is already continuing because of a stop hook.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StopState {
    Fresh,
    Continuing,
}

/// What the stop hook does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AutosaveDecision {
    Remind,
    Continue,
}

impl AutosavePolicy {
    /// Decides whether this stop deserves a reminder.
    #[must_use]
    pub const fn decide(&self, progress: SessionProgress, stop: StopState) -> AutosaveDecision {
        let enabled = matches!(self.mode, AutosaveMode::On);
        let fresh = matches!(stop, StopState::Fresh);
        let below_limit = progress.reminders < self.limit.0;
        let busy = progress.calls_since_save >= self.threshold.0;
        if enabled && fresh && below_limit && busy {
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

    fn activity(commands: &[&str]) -> Activity {
        commands.iter().fold(Activity::default(), |sum, command| {
            sum.with_call(Some(command))
        })
    }

    #[test]
    fn reminds_only_when_busy_fresh_enabled_and_below_limit() {
        let policy = AutosavePolicy::default();
        assert_eq!(
            policy.decide(progress(25, 0), StopState::Fresh),
            AutosaveDecision::Remind
        );
        assert_eq!(
            policy.decide(progress(24, 0), StopState::Fresh),
            AutosaveDecision::Continue
        );
        assert_eq!(
            policy.decide(progress(99, 2), StopState::Fresh),
            AutosaveDecision::Continue
        );
        assert_eq!(
            policy.decide(progress(99, 0), StopState::Continuing),
            AutosaveDecision::Continue
        );
        let off = AutosavePolicy {
            mode: AutosaveMode::Off,
            ..policy
        };
        assert_eq!(
            off.decide(progress(99, 0), StopState::Fresh),
            AutosaveDecision::Continue
        );
    }

    #[test]
    fn only_calls_after_the_last_save_count() {
        let busy = activity(&["ls", "ls", "ls"]);
        assert_eq!(progress(10, 0).record(busy), progress(13, 0));
        let early_save = activity(&["rustymem add x -t y -d z", "ls", "ls"]);
        assert_eq!(progress(10, 0).record(early_save), progress(2, 0));
        let late_save = activity(&["ls", "rustymem append x more"]);
        assert_eq!(progress(10, 1).record(late_save), progress(0, 1));
        assert_eq!(progress(30, 1).reminded(), progress(0, 2));
    }

    #[test]
    fn writes_count_as_saves() {
        for command in [
            "rustymem add x -t y -d z",
            "cd /tmp && ~/.local/bin/rustymem append x 'more'",
            "printf '%s' \"$S\" | rustymem cred add box --secret-stdin",
            "RUSTYMEM_DB=/tmp/x.db rustymem --json edit x -d y",
            "rustymem --db /tmp/x.db import ./memory",
            "\"${CLAUDE_PLUGIN_ROOT}/bin/rustymem\" add x -t y -d z",
            "rustymem add x -t t -d d -b - <<'EOF'\nbody\nEOF",
        ] {
            assert!(is_memory_save(command), "{command}");
        }
    }

    #[test]
    fn reads_and_other_programs_do_not_count() {
        for command in [
            "rustymem find ssh",
            "echo rustymem add x",
            "sshpass -p \"$(rustymem cred show wsus --reveal)\" ssh root@10.0.0.1",
            "SSHPASS=\"$(rustymem cred show wsus --reveal)\" sshpass -e ssh root@h",
            "rustymem cred list",
            "rustymem import ./memory --dry-run",
            "rustymem rm old-note",
            "rustymem",
        ] {
            assert!(!is_memory_save(command), "{command}");
        }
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
