//! Memory aggregate.

use crate::error::{DomainError, Field, Reason, parse_in_range};
use crate::text::{Body, Description, MemoryName, TopicName};
use crate::time::Timestamp;

/// What a memory is about; the same four types Claude Code uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryKind {
    User,
    Feedback,
    Project,
    Reference,
}

impl MemoryKind {
    /// Parses a kind name.
    pub fn parse(value: &str) -> Result<Self, DomainError> {
        match value.trim() {
            "user" => Ok(Self::User),
            "feedback" => Ok(Self::Feedback),
            "project" => Ok(Self::Project),
            "reference" => Ok(Self::Reference),
            _ => Err(DomainError::new(Field::MemoryKind, Reason::Unknown)),
        }
    }

    /// The kind name.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::User => "user",
            Self::Feedback => "feedback",
            Self::Project => "project",
            Self::Reference => "reference",
        }
    }
}

/// Whether the description is loaded at every session start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pin {
    Pinned,
    Normal,
}

impl Pin {
    /// Converts a yes or no flag.
    #[must_use]
    pub const fn from_flag(pinned: bool) -> Self {
        if pinned { Self::Pinned } else { Self::Normal }
    }

    /// Whether the memory is pinned.
    #[must_use]
    pub const fn is_pinned(self) -> bool {
        matches!(self, Self::Pinned)
    }
}

/// Whether the memory is in use or set aside.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Active,
    Archived,
}

impl Status {
    /// Converts an archived flag.
    #[must_use]
    pub const fn from_archived(archived: bool) -> Self {
        if archived {
            Self::Archived
        } else {
            Self::Active
        }
    }

    /// Whether the memory is archived.
    #[must_use]
    pub const fn is_archived(self) -> bool {
        matches!(self, Self::Archived)
    }
}

/// A stored fact, rule or reference.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Memory {
    pub name: MemoryName,
    pub topic: TopicName,
    pub kind: MemoryKind,
    pub description: Description,
    pub body: Body,
    pub pin: Pin,
    pub status: Status,
    pub created: Timestamp,
    pub updated: Timestamp,
}

/// Days without a read or an update after which a memory counts as unused, from 1 to 3650.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnusedDays(u32);

impl UnusedDays {
    /// Days used when none is given.
    const DEFAULT: u32 = 60;

    /// Checks a number of days; `None` gives 60.
    pub fn new(days: Option<u32>) -> Result<Self, DomainError> {
        let days = days.unwrap_or(Self::DEFAULT);
        parse_in_range(&days.to_string(), Field::UnusedDays, 1, 3650).map(Self)
    }

    /// The number of days.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unused_days_default_to_sixty_and_stay_in_range() {
        assert_eq!(UnusedDays::new(None).unwrap().get(), 60);
        assert_eq!(UnusedDays::new(Some(3650)).unwrap().get(), 3650);
        assert!(UnusedDays::new(Some(0)).is_err());
        assert!(UnusedDays::new(Some(3651)).is_err());
    }

    #[test]
    fn kinds_round_trip_and_reject_unknown() {
        for kind in [
            MemoryKind::User,
            MemoryKind::Feedback,
            MemoryKind::Project,
            MemoryKind::Reference,
        ] {
            assert_eq!(MemoryKind::parse(kind.as_str()).unwrap(), kind);
        }
        assert_eq!(
            MemoryKind::parse("note").unwrap_err().reason,
            Reason::Unknown
        );
    }
}
