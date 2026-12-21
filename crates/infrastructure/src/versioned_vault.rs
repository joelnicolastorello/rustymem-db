//! Credential secrets in versioned keychain entries of each database's own namespace (decision
//! 0029), with the shared service of rustymem 0.8 and older read until its secrets are moved.

use std::path::Path;

use rustymem_application::{
    AppError, BuildId, Clock, CredentialSecrets, EntryAddress, SecretReader, SecretSlot,
    StagedSecret, VaultSummary,
};
use rustymem_domain::{CredentialName, SecretValue};

use crate::entries::{EntryStore, namespace_service, version_account};
use crate::sqlite::{Adoption, Replacing, SqliteStore};

/// How long a pending version may wait for its change before a later run takes it for a cut
/// and deletes it; a change that adopts it later than this conflicts instead.
const STALE_SECONDS: i64 = 15 * 60;

/// Builds the entries of one keychain service.
pub type EntryMaker<'m> = &'m dyn Fn(&str) -> Box<dyn EntryStore>;

/// The versioned store of one open database.
pub struct VersionedVault<'a> {
    store: &'a SqliteStore,
    path: String,
    own: Box<dyn EntryStore>,
    shared: Box<dyn EntryStore>,
    namespace: String,
    claimed_here: bool,
    clock: &'a dyn Clock,
}

impl<'a> VersionedVault<'a> {
    /// The store of the database at `path`, with entries made by `entries`. A database never
    /// claimed is claimed for `path`; one claimed elsewhere (a copy, or a file that moved) may
    /// read secrets but never writes or deletes an entry until `cred claim`.
    pub fn open(
        store: &'a SqliteStore,
        path: &Path,
        entries: EntryMaker<'_>,
        shared: Box<dyn EntryStore>,
        clock: &'a dyn Clock,
    ) -> Result<Self, AppError> {
        let installation = store.installation()?;
        let here = full_path(path);
        let claimed_here = if let Some(claimed) = &installation.claimed_path {
            *claimed == here
        } else {
            store.claim_path(&here)?;
            true
        };
        Ok(Self {
            store,
            path: here,
            own: entries(&namespace_service(&installation.namespace)),
            shared,
            namespace: installation.namespace,
            claimed_here,
            clock,
        })
    }

    // Refuses a write when this file is not where its namespace was claimed.
    fn writable(&self) -> Result<(), AppError> {
        if self.claimed_here {
            Ok(())
        } else {
            Err(AppError::ForeignCopy)
        }
    }

    // Deletes the entry of a journal row; a retired version that is current again stays.
    fn delete_entry(&self, credential: &str, version: Option<u64>) -> Result<(), AppError> {
        match version {
            Some(version) if self.store.version_in_use(version)? => Ok(()),
            Some(version) => self.own.remove(&version_account(credential, version)),
            None => self.shared.remove(credential),
        }
    }

    // Now in seconds.
    fn now(&self) -> i64 {
        self.clock.now().unix_seconds()
    }
}

impl SecretReader for VersionedVault<'_> {
    fn read(&self, name: &CredentialName) -> Result<Option<SecretValue>, AppError> {
        match self.store.current_version(name.as_str())? {
            Some((version, _)) => self.own.get(&version_account(name.as_str(), version)),
            None => self.shared.get(name.as_str()),
        }
    }

    fn current(&self, name: &CredentialName) -> Result<SecretSlot, AppError> {
        Ok(match self.store.current_version(name.as_str())? {
            Some((number, holder)) => SecretSlot::Version {
                number,
                holder: holder.as_deref().map(BuildId::new).transpose()?,
            },
            None => SecretSlot::Shared,
        })
    }
}

impl CredentialSecrets for VersionedVault<'_> {
    fn reserve(&self, name: &CredentialName) -> Result<StagedSecret, AppError> {
        self.writable()?;
        let version = self.store.reserve_version(name.as_str(), self.now())?;
        Ok(StagedSecret {
            name: name.clone(),
            address: EntryAddress {
                namespace: self.namespace.clone(),
                version,
            },
            holder: None,
            replaces: None,
        })
    }

    fn stage(&self, name: &CredentialName, secret: &SecretValue) -> Result<StagedSecret, AppError> {
        let staged = self.reserve(name)?;
        let account = version_account(name.as_str(), staged.address.version);
        match self.own.put(&account, secret) {
            Ok(()) => Ok(staged),
            Err(error) => {
                // The row stays when the cleanup fails too; a later run deletes what is left.
                if self.own.remove(&account).is_ok() {
                    self.store.forget_pending(staged.address.version).ok();
                }
                Err(error)
            }
        }
    }

    fn adopt(&self, staged: &StagedSecret) -> Result<(), AppError> {
        self.writable()?;
        let replacing = match &staged.replaces {
            None => Replacing::Anything,
            Some(SecretSlot::Shared) => Replacing::Shared,
            Some(SecretSlot::Version { number, .. }) => Replacing::Version(*number),
        };
        let adoption = Adoption {
            name: staged.name.as_str(),
            version: staged.address.version,
            holder: staged.holder.as_ref().map(BuildId::as_str),
            replacing,
        };
        self.store.adopt_version(&adoption, self.now())
    }

    fn retire(&self, name: &CredentialName) -> Result<(), AppError> {
        self.writable()?;
        self.store.retire_current(name.as_str(), self.now())
    }

    fn discard(&self, staged: &StagedSecret) -> Result<(), AppError> {
        self.writable()?;
        let version = staged.address.version;
        self.own
            .remove(&version_account(staged.name.as_str(), version))?;
        self.store.forget_pending(version)
    }

    fn settle(&self) -> Result<usize, AppError> {
        if !self.claimed_here {
            return Ok(0);
        }
        self.store.retire_stale(self.now() - STALE_SECONDS)?;
        let mut left = 0;
        for row in self.store.journal()? {
            if row.pending {
                continue;
            }
            let deleted = self
                .delete_entry(&row.credential, row.version)
                .and_then(|()| self.store.forget_retired(row.id));
            if deleted.is_err() {
                left += 1;
            }
        }
        Ok(left)
    }

    fn claim_here(&self) -> Result<(), AppError> {
        self.store.claim_path(&self.path)
    }

    fn summary(&self) -> Result<VaultSummary, AppError> {
        let (shared, unsettled) = self.store.version_counts()?;
        Ok(VaultSummary {
            namespace: self.namespace.clone(),
            claimed_here: self.claimed_here,
            shared,
            unsettled,
        })
    }
}

// The full path of the database file, as recorded in a claim.
fn full_path(path: &Path) -> String {
    std::fs::canonicalize(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests;
