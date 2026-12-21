//! Use case: the receiving side of `cred handover` (decisions 0027 and 0029), run by the new
//! build.

use rustymem_domain::{CredentialName, SecretValue};

use crate::error::AppError;
use crate::ports::AddressedEntries;
use crate::vault::EntryAddress;

/// Keeps a secret handed over by the build being replaced, byte for byte, in the entry the
/// sender reserved (or, for a sender of 0.8, in the shared service), and confirms only after
/// reading it back.
pub struct ReceiveSecret<'a> {
    entries: &'a dyn AddressedEntries,
}

impl<'a> ReceiveSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(entries: &'a dyn AddressedEntries) -> Self {
        Self { entries }
    }

    /// Stores `secret` exactly as given (no line break is dropped) at `at`, reads it back and
    /// returns how many bytes are kept; a read-back that differs is a keychain failure.
    pub fn execute(
        &self,
        name: &str,
        at: Option<&EntryAddress>,
        secret: &str,
    ) -> Result<usize, AppError> {
        let name = CredentialName::new(name)?;
        let secret = SecretValue::from_stored(secret)?;
        self.entries.write(&name, at, &secret)?;
        match self.entries.read(&name, at)? {
            Some(kept) if kept == secret => Ok(kept.expose().len()),
            _ => Err(AppError::SecretStore {
                detail: format!("{} was not kept as it was given", name.as_str()),
            }),
        }
    }
}

/// The one line the receiving build prints once a secret is kept: the sender requires exactly
/// this, with the byte count of what it sent, before it lets its own copy go.
#[must_use]
pub fn handover_receipt(name: &CredentialName, bytes: usize) -> String {
    format!("received {} {bytes}\n", name.as_str())
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    /// A keychain that may keep a changed value.
    struct Vault {
        kept: RefCell<Option<SecretValue>>,
        trims: bool,
    }

    impl AddressedEntries for Vault {
        fn write(
            &self,
            _: &CredentialName,
            _: Option<&EntryAddress>,
            secret: &SecretValue,
        ) -> Result<(), AppError> {
            let value = if self.trims {
                SecretValue::new(secret.expose())?
            } else {
                secret.clone()
            };
            *self.kept.borrow_mut() = Some(value);
            Ok(())
        }
        fn read(
            &self,
            _: &CredentialName,
            _: Option<&EntryAddress>,
        ) -> Result<Option<SecretValue>, AppError> {
            Ok(self.kept.borrow().clone())
        }
    }

    #[test]
    fn a_trailing_line_break_is_kept_and_counted() {
        let vault = Vault {
            kept: RefCell::new(None),
            trims: false,
        };
        let bytes = ReceiveSecret::new(&vault)
            .execute("box", None, "key\n")
            .unwrap();
        assert_eq!(bytes, 4);
        assert_eq!(vault.kept.borrow().as_ref().unwrap().expose(), "key\n");
    }

    #[test]
    fn a_value_kept_differently_is_not_confirmed() {
        let vault = Vault {
            kept: RefCell::new(None),
            trims: true,
        };
        assert!(matches!(
            ReceiveSecret::new(&vault).execute("box", None, "key\n"),
            Err(AppError::SecretStore { .. })
        ));
    }

    #[test]
    fn an_address_must_be_a_namespace_and_a_version() {
        assert!(EntryAddress::parse(&"a".repeat(32), 3).is_ok());
        assert!(EntryAddress::parse(&"A".repeat(32), 3).is_err());
        assert!(EntryAddress::parse("../x", 3).is_err());
        assert!(EntryAddress::parse(&"a".repeat(32), 0).is_err());
    }
}
