//! Search requests.

use crate::error::{DomainError, Field, Reason, parse_in_range};

const MAX_TERMS: usize = 16;
const TERM_MAX: usize = 64;

/// Words to look for, split on spaces.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchText(Vec<String>);

impl SearchText {
    /// Splits and checks the words.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let terms: Vec<String> = value
            .split_whitespace()
            .map(|term| term.chars().filter(|c| !c.is_control()).collect::<String>())
            .filter(|term| !term.is_empty())
            .collect();
        if terms.is_empty() {
            return Err(DomainError::new(Field::SearchText, Reason::Empty));
        }
        if terms.len() > MAX_TERMS {
            return Err(DomainError::new(
                Field::SearchText,
                Reason::TooMany { max: MAX_TERMS },
            ));
        }
        if terms.iter().any(|term| term.chars().count() > TERM_MAX) {
            return Err(DomainError::new(
                Field::SearchText,
                Reason::TooLong { max: TERM_MAX },
            ));
        }
        Ok(Self(terms))
    }

    /// The words.
    #[must_use]
    pub fn terms(&self) -> &[String] {
        &self.0
    }
}

/// Most results returned, from 1 to 50.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResultLimit(u32);

impl ResultLimit {
    /// Checks a limit.
    pub fn new(value: u32) -> Result<Self, DomainError> {
        parse_in_range(&value.to_string(), Field::ResultLimit, 1, 50).map(Self)
    }

    /// The limit.
    #[must_use]
    pub const fn get(self) -> u32 {
        self.0
    }
}

impl Default for ResultLimit {
    // Five hits keep search answers short.
    fn default() -> Self {
        Self(5)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words_and_rejects_empty_or_huge_queries() {
        assert_eq!(
            SearchText::new("  ssh  wsus ").unwrap().terms(),
            ["ssh", "wsus"]
        );
        assert_eq!(SearchText::new("   ").unwrap_err().reason, Reason::Empty);
        assert!(SearchText::new(&"x".repeat(65)).is_err());
        let many = vec!["word"; 17].join(" ");
        assert_eq!(
            SearchText::new(&many).unwrap_err().reason,
            Reason::TooMany { max: 16 }
        );
        assert!(ResultLimit::new(0).is_err());
        assert_eq!(ResultLimit::default().get(), 5);
    }
}
