//! Rules that decide when to remind the assistant to save what it learned.

use crate::error::{DomainError, Field, Reason, parse_in_range};

const SESSION_ID_MAX: usize = 128;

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

/// Activity of one session since its last save or reminder.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionProgress {
    pub calls_since_save: u32,
    pub reminders: u32,
}

impl SessionProgress {
    /// Adds the tool calls read from the transcript; a memory write restarts the count.
    #[must_use]
    pub const fn record(self, tool_calls: u32, saved: bool) -> Self {
        let calls_since_save = if saved {
            0
        } else {
            self.calls_since_save.saturating_add(tool_calls)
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
    fn saving_and_reminding_restart_the_count() {
        assert_eq!(progress(10, 0).record(5, false), progress(15, 0));
        assert_eq!(progress(10, 0).record(5, true), progress(0, 0));
        assert_eq!(progress(30, 1).reminded(), progress(0, 2));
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
