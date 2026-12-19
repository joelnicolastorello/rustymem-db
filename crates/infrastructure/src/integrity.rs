//! The integrity seal (decision 0025): an HMAC key that only rustymem can read from the system
//! keychain seals the security state kept in the database and chains the log of secret uses, so
//! a program that edits the database file directly is noticed.

use std::cell::Cell;
use std::fmt::Write;
use std::path::Path;

use hmac::{Hmac, KeyInit, Mac};
use rustymem_application::{
    AppError, ApprovalGrants, Integrity, IntegrityGuard, LogChain, SecretUseLog, SecretVault,
};
use rustymem_domain::{
    CredentialName, ResultLimit, SecretAction, SecretUse, SecretValue, Timestamp,
};
use sha2::{Digest, Sha256};

use crate::keychain::KeyringVault;
use crate::sqlite::{SqliteStore, use_text};

/// The keychain service of the seal keys, one key per database.
const SEAL_SERVICE: &str = "rustymem-db-integrity";

/// The seal over one database, with its key in the keychain.
pub struct SealKeeper<'a> {
    store: &'a SqliteStore,
    vault: KeyringVault,
    account: CredentialName,
    at_start: Cell<Option<Integrity>>,
}

/// The key as it was found.
enum Key {
    Found(Vec<u8>),
    Missing,
    NoStore,
}

impl<'a> SealKeeper<'a> {
    /// The seal of the database at `path`; the key's name comes from the path.
    pub fn new(store: &'a SqliteStore, path: &Path) -> Result<Self, AppError> {
        let full = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let digest = Sha256::digest(full.to_string_lossy().as_bytes());
        let short = hex(&digest[..8]);
        Ok(Self {
            store,
            vault: KeyringVault::new(SEAL_SERVICE),
            account: CredentialName::new(&format!("seal-{short}"))?,
            at_start: Cell::new(None),
        })
    }

    /// Seals again after this command changed settings or credentials, when the state was
    /// intact before it; a broken seal stays broken until the owner reseals.
    pub fn refresh(&self) -> Result<(), AppError> {
        if self.integrity()? != Integrity::Intact {
            return Ok(());
        }
        let Key::Found(key) = self.key() else {
            return Ok(());
        };
        self.store.atomically(|| {
            let seal = mac(&key, &self.store.security_state()?);
            self.store.put_seal(Some(&seal))
        })
    }

    // Reads the key from the keychain.
    fn key(&self) -> Key {
        match self.vault.read(&self.account) {
            Ok(Some(value)) => decode(value.expose()).map_or(Key::Missing, Key::Found),
            Ok(None) => Key::Missing,
            Err(_) => Key::NoStore,
        }
    }

    // Compares the state with its seal now.
    fn check(&self, key: &Key) -> Result<Integrity, AppError> {
        Ok(match (key, self.store.stored_seal()?) {
            (Key::NoStore, _) => Integrity::Unavailable,
            (Key::Missing, None) if !self.store.any_sealed_use()? => Integrity::Unsealed,
            (Key::Found(key), Some(seal)) if mac(key, &self.store.security_state()?) == seal => {
                Integrity::Intact
            }
            _ => Integrity::Tampered,
        })
    }

    // Writes a change and, when the state was intact just before it, seals the result.
    fn sealed_write(
        &self,
        write: impl FnOnce(&Key) -> Result<(), AppError>,
    ) -> Result<(), AppError> {
        let key = self.key();
        self.store.atomically(|| {
            let intact = self.check(&key)? == Integrity::Intact;
            write(&key)?;
            if let (true, Key::Found(secret)) = (intact, &key) {
                let seal = mac(secret, &self.store.security_state()?);
                self.store.put_seal(Some(&seal))?;
            }
            Ok(())
        })
    }
}

impl IntegrityGuard for SealKeeper<'_> {
    // The new build seals again with `cred seal`.
    fn release(&self) -> Result<(), AppError> {
        self.store.atomically(|| {
            self.store.put_seal(None)?;
            self.store.forget_use_seals()
        })?;
        self.vault.delete(&self.account)
    }

    fn integrity(&self) -> Result<Integrity, AppError> {
        if let Some(known) = self.at_start.get() {
            return Ok(known);
        }
        let state = self.check(&self.key())?;
        self.at_start.set(Some(state));
        Ok(state)
    }

    fn reseal(&self) -> Result<(), AppError> {
        let key = match self.key() {
            Key::Found(key) => key,
            Key::Missing => self.new_key()?,
            Key::NoStore => {
                return Err(AppError::SecretStore {
                    detail: "no secret store to keep the seal key in".to_owned(),
                });
            }
        };
        self.store.atomically(|| {
            let seal = mac(&key, &self.store.security_state()?);
            self.store.put_seal(Some(&seal))
        })?;
        self.at_start.set(Some(Integrity::Intact));
        Ok(())
    }

    fn log_chain(&self) -> Result<LogChain, AppError> {
        let Key::Found(key) = self.key() else {
            return Ok(LogChain::Unsealed);
        };
        let links = self.store.log_links()?;
        let total = links.len();
        let mut sealed = 0;
        for (position, pair) in links.windows(2).enumerate() {
            let [before, link] = pair else { continue };
            let Some(seal) = &link.seal else {
                if before.seal.is_some() {
                    return Ok(LogChain::Broken {
                        from_newest: total - position - 1,
                    });
                }
                continue;
            };
            let previous = before.seal.as_deref().unwrap_or("");
            if mac(&key, &format!("{previous}\n{}", link.text)) != *seal {
                return Ok(LogChain::Broken {
                    from_newest: total - position - 1,
                });
            }
            sealed += 1;
        }
        Ok(if sealed == 0 {
            LogChain::Unsealed
        } else {
            LogChain::Intact { sealed }
        })
    }
}

impl SealKeeper<'_> {
    // Makes and stores a new random key.
    fn new_key(&self) -> Result<Vec<u8>, AppError> {
        let mut key = vec![0_u8; 32];
        getrandom::fill(&mut key).map_err(|error| AppError::SecretStore {
            detail: error.to_string(),
        })?;
        let text = hex(&key);
        self.vault.store(&self.account, &SecretValue::new(&text)?)?;
        Ok(key)
    }
}

impl SecretUseLog for SealKeeper<'_> {
    // Chains the entry to the one before it when the key is there.
    fn record(&self, entry: &SecretUse) -> Result<(), AppError> {
        self.sealed_write(|key| {
            let seal = match key {
                Key::Found(key) => {
                    let previous = self.store.newest_log_seal()?.unwrap_or_default();
                    Some(mac(key, &format!("{previous}\n{}", use_text(entry))))
                }
                Key::Missing | Key::NoStore => None,
            };
            self.store.record_use(entry, seal.as_deref())
        })
    }

    fn recent(&self, limit: ResultLimit) -> Result<Vec<SecretUse>, AppError> {
        self.store.recent(limit)
    }
}

impl ApprovalGrants for SealKeeper<'_> {
    fn grant(
        &self,
        credential: &CredentialName,
        action: SecretAction,
        until: Timestamp,
    ) -> Result<(), AppError> {
        self.sealed_write(|_| self.store.put_grant(credential, action, until))
    }

    fn covered(
        &self,
        credential: &CredentialName,
        action: SecretAction,
        now: Timestamp,
    ) -> Result<bool, AppError> {
        self.store.grant_covers(credential, action, now)
    }
}

/// HMAC-SHA256 of `text` as hexadecimal.
fn mac(key: &[u8], text: &str) -> String {
    let Ok(mut hmac) = <Hmac<Sha256> as KeyInit>::new_from_slice(key) else {
        return String::new();
    };
    hmac.update(text.as_bytes());
    hex(&hmac.finalize().into_bytes())
}

/// Bytes as lowercase hexadecimal.
pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .fold(String::with_capacity(bytes.len() * 2), |mut text, byte| {
            let _ = write!(text, "{byte:02x}");
            text
        })
}

/// The key bytes from hexadecimal.
fn decode(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|start| u8::from_str_radix(text.get(start..start + 2)?, 16).ok())
        .collect()
}
