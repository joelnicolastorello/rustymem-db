//! The passphrase that seals a migration bundle.

use std::fmt;

use zeroize::Zeroizing;

use crate::error::{DomainError, Field, Reason};

const PASSPHRASE_MIN_CHARS: u32 = 12;
const PASSPHRASE_MAX_CHARS: u32 = 1024;

/// A passphrase of 12 to 1024 characters; never printed by `Debug` and wiped when dropped.
#[derive(Clone)]
pub struct Passphrase(Zeroizing<String>);

impl Passphrase {
    /// Validates a passphrase, keeping it exactly as given.
    pub fn new(value: &str) -> Result<Self, DomainError> {
        let chars = u32::try_from(value.chars().count()).unwrap_or(u32::MAX);
        if !(PASSPHRASE_MIN_CHARS..=PASSPHRASE_MAX_CHARS).contains(&chars) {
            return Err(DomainError::new(
                Field::Passphrase,
                Reason::OutOfRange {
                    min: PASSPHRASE_MIN_CHARS,
                    max: PASSPHRASE_MAX_CHARS,
                },
            ));
        }
        Ok(Self(Zeroizing::new(value.to_owned())))
    }

    /// The passphrase in clear text, only to derive the key of a bundle.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Passphrase {
    // Hides the value in logs and panics.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("<hidden>")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn length_is_counted_in_characters_and_the_value_stays_hidden() {
        assert!(Passphrase::new(&"a".repeat(11)).is_err());
        assert!(Passphrase::new(&"a".repeat(12)).is_ok());
        assert!(Passphrase::new(&"ñ".repeat(12)).is_ok());
        assert!(Passphrase::new(&"a".repeat(1024)).is_ok());
        assert_eq!(
            Passphrase::new(&"a".repeat(1025)).unwrap_err().reason,
            Reason::OutOfRange { min: 12, max: 1024 }
        );
        let secret = Passphrase::new("correct horse battery").unwrap();
        assert_eq!(format!("{secret:?}"), "<hidden>");
        assert_eq!(secret.expose(), "correct horse battery");
    }
}
