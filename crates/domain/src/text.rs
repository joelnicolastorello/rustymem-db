//! Validated names and texts.

use crate::error::{DomainError, Field, Reason};

const NAME_MAX: usize = 80;
const DESCRIPTION_MAX: usize = 300;
const BODY_MAX_BYTES: usize = 64 * 1024;

/// Checks a slug: lowercase ASCII letters, digits, '-', '_' or '.', starting with a letter or digit.
pub(crate) fn check_slug(value: &str, field: Field) -> Result<(), DomainError> {
    let Some(first) = value.chars().next() else {
        return Err(DomainError::new(field, Reason::Empty));
    };
    if value.len() > NAME_MAX {
        return Err(DomainError::new(field, Reason::TooLong { max: NAME_MAX }));
    }
    let valid_first = first.is_ascii_lowercase() || first.is_ascii_digit();
    let valid_rest = value
        .chars()
        .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_' | '.'));
    if valid_first && valid_rest {
        Ok(())
    } else {
        Err(DomainError::new(field, Reason::BadCharacter))
    }
}

/// Checks a single trimmed line of limited length.
pub(crate) fn check_line(value: &str, field: Field, max: usize) -> Result<(), DomainError> {
    if value.is_empty() {
        return Err(DomainError::new(field, Reason::Empty));
    }
    if value.contains(['\n', '\r']) {
        return Err(DomainError::new(field, Reason::MultiLine));
    }
    if value.chars().any(char::is_control) {
        return Err(DomainError::new(field, Reason::BadCharacter));
    }
    if value.chars().count() > max {
        return Err(DomainError::new(field, Reason::TooLong { max }));
    }
    Ok(())
}

/// Unique name of a memory.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MemoryName(String);

impl MemoryName {
    /// Validates a memory name.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        check_slug(value, Field::MemoryName)?;
        Ok(Self(value.to_owned()))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Unique name of a topic.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TopicName(String);

impl TopicName {
    /// Validates a topic name.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        check_slug(value, Field::TopicName)?;
        Ok(Self(value.to_owned()))
    }

    /// The name as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// One-line summary shown in indexes and search results.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Description(String);

impl Description {
    /// Trims and validates a one-line description.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let trimmed = value.trim();
        check_line(trimmed, Field::Description, DESCRIPTION_MAX)?;
        Ok(Self(trimmed.to_owned()))
    }

    /// Builds a description from the first non-empty line of a text, cut to the length limit.
    pub fn excerpt(text: &str) -> Result<Self, DomainError> {
        let line = text
            .lines()
            .map(str::trim)
            .find(|line| !line.is_empty())
            .unwrap_or("");
        let cut: String = line
            .chars()
            .filter(|c| !c.is_control())
            .take(DESCRIPTION_MAX)
            .collect();
        Self::new(&cut)
    }

    /// The description as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Free text of a memory, with Unix line endings and no surrounding blank lines.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body(String);

impl Body {
    /// Normalizes line endings and validates size and characters.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let normalized = value.replace("\r\n", "\n");
        let trimmed = normalized.trim_end().trim_start_matches('\n');
        if trimmed.len() > BODY_MAX_BYTES {
            return Err(DomainError::new(
                Field::Body,
                Reason::TooLong {
                    max: BODY_MAX_BYTES,
                },
            ));
        }
        if trimmed
            .chars()
            .any(|c| c.is_control() && c != '\n' && c != '\t')
        {
            return Err(DomainError::new(Field::Body, Reason::BadCharacter));
        }
        Ok(Self(trimmed.to_owned()))
    }

    /// Returns the body with a new paragraph at the end, keeping the size limit.
    pub fn appended(&self, extra: &Body) -> Result<Self, DomainError> {
        if self.0.is_empty() {
            return Ok(extra.clone());
        }
        if extra.0.is_empty() {
            return Ok(self.clone());
        }
        Self::new(&format!("{}\n\n{}", self.0, extra.0))
    }

    /// The body as text.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn slugs_accept_kebab_case_and_reject_the_rest() {
        assert!(MemoryName::new("user-is-blind").is_ok());
        assert!(MemoryName::new("wsus-246.v2_a").is_ok());
        assert_eq!(MemoryName::new("").unwrap_err().reason, Reason::Empty);
        assert_eq!(
            MemoryName::new("-x").unwrap_err().reason,
            Reason::BadCharacter
        );
        assert_eq!(
            MemoryName::new("Upper").unwrap_err().reason,
            Reason::BadCharacter
        );
        assert_eq!(TopicName::new("a b").unwrap_err().field, Field::TopicName);
        assert_eq!(
            MemoryName::new(&"a".repeat(81)).unwrap_err().reason,
            Reason::TooLong { max: 80 }
        );
    }

    #[test]
    fn descriptions_are_single_trimmed_lines() {
        assert_eq!(Description::new("  hi  ").unwrap().as_str(), "hi");
        assert_eq!(
            Description::new("a\nb").unwrap_err().reason,
            Reason::MultiLine
        );
        assert_eq!(Description::new("   ").unwrap_err().reason, Reason::Empty);
        assert_eq!(
            Description::excerpt("\n\n  first line\nsecond")
                .unwrap()
                .as_str(),
            "first line"
        );
    }

    #[test]
    fn bodies_normalize_and_append() {
        let body = Body::new("\n\nline\r\nnext  \n\n").unwrap();
        assert_eq!(body.as_str(), "line\nnext");
        let joined = body.appended(&Body::new("more").unwrap()).unwrap();
        assert_eq!(joined.as_str(), "line\nnext\n\nmore");
        assert_eq!(
            Body::new("a\u{7}b").unwrap_err().reason,
            Reason::BadCharacter
        );
        let big = "x".repeat(BODY_MAX_BYTES + 1);
        assert_eq!(Body::new(&big).unwrap_err().field, Field::Body);
    }

    proptest! {
        #[test]
        fn valid_slugs_round_trip(name in "[a-z0-9][a-z0-9._-]{0,79}") {
            let parsed = MemoryName::new(&name).unwrap();
            prop_assert_eq!(parsed.as_str(), name.as_str());
        }

        #[test]
        fn slugs_never_contain_spaces_or_uppercase(name in ".*[ A-Z/\\\\].*") {
            prop_assert!(MemoryName::new(&name).is_err());
        }
    }
}
