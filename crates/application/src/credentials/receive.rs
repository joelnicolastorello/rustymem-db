//! Use case: the receiving side of `cred handover` (decision 0027), run by the new build.

use rustymem_domain::{CredentialName, SecretValue};

use crate::error::AppError;
use crate::ports::SecretVault;

/// Keeps a secret handed over by the build being replaced, byte for byte, and confirms only
/// after reading it back.
pub struct ReceiveSecret<'a> {
    secrets: &'a dyn SecretVault,
}

impl<'a> ReceiveSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(secrets: &'a dyn SecretVault) -> Self {
        Self { secrets }
    }

    /// Stores `secret` exactly as given (no line break is dropped), reads it back and returns
    /// how many bytes are kept; a read-back that differs is a keychain failure.
    pub fn execute(&self, name: &str, secret: &str) -> Result<usize, AppError> {
        let name = CredentialName::new(name)?;
        let secret = SecretValue::from_stored(secret)?;
        self.secrets.store(&name, &secret)?;
        match self.secrets.read(&name)? {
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

    impl SecretVault for Vault {
        fn store(&self, _: &CredentialName, secret: &SecretValue) -> Result<(), AppError> {
            let value = if self.trims {
                SecretValue::new(secret.expose())?
            } else {
                secret.clone()
            };
            *self.kept.borrow_mut() = Some(value);
            Ok(())
        }
        fn read(&self, _: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            Ok(self.kept.borrow().clone())
        }
        fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
            Ok(())
        }
    }

    #[test]
    fn a_trailing_line_break_is_kept_and_counted() {
        let vault = Vault {
            kept: RefCell::new(None),
            trims: false,
        };
        let bytes = ReceiveSecret::new(&vault).execute("box", "key\n").unwrap();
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
            ReceiveSecret::new(&vault).execute("box", "key\n"),
            Err(AppError::SecretStore { .. })
        ));
    }
}
