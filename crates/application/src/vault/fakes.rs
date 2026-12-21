//! A versioned secret store in memory, with the shared service of older versions beside it.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;

use rustymem_domain::{CredentialName, SecretValue};

use super::{BuildId, EntryAddress, SecretSlot, StagedSecret, VaultSummary};
use crate::error::AppError;
use crate::ports::{CredentialSecrets, SecretReader};

/// What a transaction may change; kept aside to undo a rollback.
#[derive(Clone, Default)]
pub(crate) struct Records {
    /// Current version of each credential.
    pub current: BTreeMap<String, u64>,
    /// Versions written or reserved and not adopted yet, by credential.
    pub pending: BTreeMap<u64, String>,
    /// Entries marked for deletion: a version, or `None` for the shared entry of a name.
    pub retired: Vec<(String, Option<u64>)>,
    /// The build that wrote a version, when another build did.
    pub holders: BTreeMap<u64, BuildId>,
}

/// Entries by version, the shared service by name, and the records of the database.
#[derive(Default)]
pub(crate) struct Versions {
    pub entries: RefCell<BTreeMap<u64, SecretValue>>,
    pub shared: RefCell<BTreeMap<String, SecretValue>>,
    pub records: RefCell<Records>,
    pub next: Cell<u64>,
    /// Each call, in order: stage, reserve, adopt, retire, discard, settle.
    pub events: RefCell<Vec<String>>,
    /// The next stage fails as a locked keychain would.
    pub stage_fails: Cell<bool>,
}

impl Versions {
    /// The current secret of a name, as a reader would get it.
    pub(crate) fn secret_of(&self, name: &str) -> Option<String> {
        let name = CredentialName::new(name).ok()?;
        self.read(&name)
            .ok()
            .flatten()
            .map(|s| s.expose().to_owned())
    }

    /// Puts a secret in the shared service, as rustymem 0.8 kept it.
    pub(crate) fn share(&self, name: &str, secret: &str) {
        self.shared
            .borrow_mut()
            .insert(name.to_owned(), SecretValue::from_stored(secret).unwrap());
    }

    // Notes one call.
    fn note(&self, event: &str) {
        self.events.borrow_mut().push(event.to_owned());
    }

    // A new version number.
    fn take_version(&self) -> u64 {
        let version = self.next.get() + 1;
        self.next.set(version);
        version
    }
}

impl SecretReader for Versions {
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        let current = self.records.borrow().current.get(name.as_str()).copied();
        Ok(match current {
            Some(version) => self.entries.borrow().get(&version).cloned(),
            None => self.shared.borrow().get(name.as_str()).cloned(),
        })
    }

    fn current(&self, name: &CredentialName) -> Result<SecretSlot, AppError> {
        let records = self.records.borrow();
        Ok(match records.current.get(name.as_str()) {
            Some(number) => SecretSlot::Version {
                number: *number,
                holder: records.holders.get(number).cloned(),
            },
            None => SecretSlot::Shared,
        })
    }
}

impl CredentialSecrets for Versions {
    fn reserve(&self, name: &CredentialName) -> Result<StagedSecret, AppError> {
        self.note("reserve");
        let version = self.take_version();
        self.records
            .borrow_mut()
            .pending
            .insert(version, name.as_str().to_owned());
        Ok(StagedSecret {
            name: name.clone(),
            address: EntryAddress {
                namespace: "test".to_owned(),
                version,
            },
            holder: None,
            replaces: None,
        })
    }

    fn stage(&self, name: &CredentialName, secret: &SecretValue) -> Result<StagedSecret, AppError> {
        if self.stage_fails.replace(false) {
            return Err(AppError::SecretStore {
                detail: "locked".to_owned(),
            });
        }
        let staged = self.reserve(name)?;
        self.events.borrow_mut().pop();
        self.note("stage");
        self.entries
            .borrow_mut()
            .insert(staged.address.version, secret.clone());
        Ok(staged)
    }

    fn adopt(&self, staged: &StagedSecret) -> Result<(), AppError> {
        self.note("adopt");
        let slot = self.current(&staged.name)?;
        let mut records = self.records.borrow_mut();
        let version = staged.address.version;
        let still_pending = records.pending.remove(&version).is_some();
        if !still_pending
            || staged
                .replaces
                .as_ref()
                .is_some_and(|wanted| *wanted != slot)
        {
            return Err(AppError::Conflict);
        }
        let name = staged.name.as_str().to_owned();
        if let Some(holder) = &staged.holder {
            records.holders.insert(version, holder.clone());
        }
        match records.current.insert(name.clone(), version) {
            Some(previous) => records.retired.push((name, Some(previous))),
            None if staged.replaces == Some(SecretSlot::Shared) => {
                records.retired.push((name, None));
            }
            None => {}
        }
        Ok(())
    }

    fn retire(&self, name: &CredentialName) -> Result<(), AppError> {
        self.note("retire");
        let mut records = self.records.borrow_mut();
        let previous = records.current.remove(name.as_str());
        records.retired.push((name.as_str().to_owned(), previous));
        Ok(())
    }

    fn discard(&self, staged: &StagedSecret) -> Result<(), AppError> {
        self.note("discard");
        let version = staged.address.version;
        self.records.borrow_mut().pending.remove(&version);
        self.entries.borrow_mut().remove(&version);
        Ok(())
    }

    fn settle(&self) -> Result<usize, AppError> {
        self.note("settle");
        let retired = std::mem::take(&mut self.records.borrow_mut().retired);
        for (name, version) in retired {
            match version {
                Some(version) => self.entries.borrow_mut().remove(&version),
                None => self.shared.borrow_mut().remove(&name),
            };
        }
        Ok(0)
    }

    fn summary(&self) -> Result<VaultSummary, AppError> {
        let records = self.records.borrow();
        Ok(VaultSummary {
            namespace: "test".to_owned(),
            claimed_here: true,
            shared: self.shared.borrow().len(),
            unsettled: records.pending.len() + records.retired.len(),
        })
    }

    fn claim_here(&self) -> Result<(), AppError> {
        self.note("claim");
        Ok(())
    }
}
