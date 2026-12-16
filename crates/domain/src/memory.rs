//! Memory aggregate.

use crate::error::{DomainError, Field, Reason};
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

#[cfg(test)]
mod tests {
    use super::*;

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
