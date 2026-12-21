//! The entries the receiving side of `cred handover` writes: the version the sender reserved in
//! its own namespace, or the shared service when the sender is rustymem 0.8 or older.

use rustymem_application::{AddressedEntries, AppError, EntryAddress};
use rustymem_domain::{CredentialName, SecretValue};

use crate::entries::{EntryStore, namespace_service, version_account};
use crate::versioned_vault::EntryMaker;

/// Entries of any namespace, and the shared service.
pub struct ReceivingEntries<'m> {
    entries: EntryMaker<'m>,
    shared: Box<dyn EntryStore>,
}

impl<'m> ReceivingEntries<'m> {
    /// Uses `entries` to reach a namespace and `shared` for the old service.
    #[must_use]
    pub fn new(entries: EntryMaker<'m>, shared: Box<dyn EntryStore>) -> Self {
        Self { entries, shared }
    }

    // The store and account of an entry.
    fn locate(
        &self,
        name: &CredentialName,
        at: &EntryAddress,
    ) -> Result<(Box<dyn EntryStore>, String), AppError> {
        let address = EntryAddress::parse(&at.namespace, at.version)?;
        Ok((
            (self.entries)(&namespace_service(&address.namespace)),
            version_account(name.as_str(), address.version),
        ))
    }
}

impl AddressedEntries for ReceivingEntries<'_> {
    // A reserved version is new, so an entry already there is refused, never replaced.
    fn write(
        &self,
        name: &CredentialName,
        at: Option<&EntryAddress>,
        secret: &SecretValue,
    ) -> Result<(), AppError> {
        let Some(at) = at else {
            return self.shared.put(name.as_str(), secret);
        };
        let (store, account) = self.locate(name, at)?;
        if store.get(&account)?.is_some() {
            return Err(AppError::SecretStore {
                detail: format!("{account} already exists; it was not replaced"),
            });
        }
        store.put(&account, secret)
    }

    fn read(
        &self,
        name: &CredentialName,
        at: Option<&EntryAddress>,
    ) -> Result<Option<SecretValue>, AppError> {
        let Some(at) = at else {
            return self.shared.get(name.as_str());
        };
        let (store, account) = self.locate(name, at)?;
        store.get(&account)
    }
}
