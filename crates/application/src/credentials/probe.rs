//! Round trip through the keychain, for `doctor`.

use rustymem_domain::{CredentialName, SecretValue};

use crate::error::AppError;
use crate::ports::{Clock, SecretVault};
use crate::views::{KeychainProbe, ProbeStep};

/// Credential name of the probe entry.
const PROBE_NAME: &str = "rustymem-doctor-probe";

/// Stores, reads and deletes a throwaway secret.
pub struct ProbeKeychain<'a> {
    secrets: &'a dyn SecretVault,
    clock: &'a dyn Clock,
}

impl<'a> ProbeKeychain<'a> {
    /// Wires the probe.
    #[must_use]
    pub fn new(secrets: &'a dyn SecretVault, clock: &'a dyn Clock) -> Self {
        Self { secrets, clock }
    }

    /// Runs the round trip; the probe secret never leaves this method.
    pub fn execute(&self) -> Result<KeychainProbe, AppError> {
        let name = CredentialName::new(PROBE_NAME)?;
        let secret = SecretValue::new(&format!("probe-{:x}", self.clock.now().unix_seconds()))?;
        if let Err(error) = self.secrets.store(&name, &secret) {
            return Ok(failed(ProbeStep::Store, &error));
        }
        let step = match self.secrets.read(&name) {
            Ok(Some(read)) if read == secret => None,
            Ok(Some(_)) => Some((
                ProbeStep::Match,
                "the stored secret came back different".to_owned(),
            )),
            Ok(None) => Some((ProbeStep::Read, "nothing came back".to_owned())),
            Err(error) => Some((ProbeStep::Read, detail(&error))),
        };
        let deleted = self.secrets.delete(&name);
        Ok(match (step, deleted) {
            (Some((step, text)), _) => KeychainProbe::Failed { step, detail: text },
            (None, Err(error)) => failed(ProbeStep::Delete, &error),
            (None, Ok(())) => KeychainProbe::Working,
        })
    }
}

/// A failed step with the detail of its error.
fn failed(step: ProbeStep, error: &AppError) -> KeychainProbe {
    KeychainProbe::Failed {
        step,
        detail: detail(error),
    }
}

/// The detail of a keychain error, or its text for any other.
fn detail(error: &AppError) -> String {
    match error {
        AppError::SecretStore { detail } => detail.clone(),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use rustymem_domain::Timestamp;

    use super::*;

    /// A keychain that holds one secret and fails on demand.
    struct Vault {
        fail_at: Option<ProbeStep>,
        kept: RefCell<Option<SecretValue>>,
    }

    impl SecretVault for Vault {
        fn store(&self, _: &CredentialName, secret: &SecretValue) -> Result<(), AppError> {
            if self.fail_at == Some(ProbeStep::Store) {
                return Err(AppError::SecretStore {
                    detail: "locked".to_owned(),
                });
            }
            *self.kept.borrow_mut() = Some(secret.clone());
            Ok(())
        }
        fn read(&self, _: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            match self.fail_at {
                Some(ProbeStep::Read) => Ok(None),
                Some(ProbeStep::Match) => Ok(Some(SecretValue::new("other").unwrap())),
                _ => Ok(self.kept.borrow().clone()),
            }
        }
        fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
            if self.fail_at == Some(ProbeStep::Delete) {
                return Err(AppError::SecretStore {
                    detail: "denied".to_owned(),
                });
            }
            *self.kept.borrow_mut() = None;
            Ok(())
        }
    }

    struct Fixed;

    impl Clock for Fixed {
        fn now(&self) -> Timestamp {
            Timestamp::from_unix_seconds(255)
        }
    }

    fn probe(fail_at: Option<ProbeStep>) -> (KeychainProbe, bool) {
        let vault = Vault {
            fail_at,
            kept: RefCell::new(None),
        };
        let result = ProbeKeychain::new(&vault, &Fixed).execute().unwrap();
        let left_behind = vault.kept.borrow().is_some();
        (result, left_behind)
    }

    #[test]
    fn a_working_keychain_is_left_clean() {
        assert_eq!(probe(None), (KeychainProbe::Working, false));
    }

    #[test]
    fn each_failing_step_is_named_and_the_probe_is_removed() {
        for step in [
            ProbeStep::Store,
            ProbeStep::Read,
            ProbeStep::Delete,
            ProbeStep::Match,
        ] {
            let (result, left_behind) = probe(Some(step));
            assert!(
                matches!(result, KeychainProbe::Failed { step: got, .. } if got == step),
                "{step:?}"
            );
            assert!(!left_behind || step == ProbeStep::Delete, "{step:?}");
        }
    }
}
