//! Texts of `migrate export` and `migrate import`.

use rustymem_application::{BundleFailure, ExportedMigration, ImportedMigration};

/// Prompt for the passphrase of a bundle; `again` asks for the confirmation.
pub(crate) const fn passphrase_prompt(again: bool) -> &'static str {
    if again {
        "Repeat the passphrase: "
    } else {
        "Passphrase for the bundle (12 to 1024 characters): "
    }
}

/// Result of a migration export.
pub(crate) fn migration_exported(done: &ExportedMigration, file: &str) -> String {
    format!(
        "migration bundle written to {file}: the database and {} secrets, {} bytes. Keep the passphrase: without it the file cannot be opened.\n",
        done.secrets, done.file_bytes
    )
}

/// Result of a migration import.
pub(crate) fn migration_imported(done: &ImportedMigration) -> String {
    let mut text = format!(
        "restored the database ({} bytes) and {} secrets\n",
        done.database_bytes, done.secrets
    );
    if let Some(copy) = &done.safety_copy {
        text.push_str("the previous database was copied to ");
        text.push_str(&copy.display().to_string());
        text.push('\n');
    }
    if !done.kept_settings.is_empty() {
        let keys: Vec<&str> = done.kept_settings.iter().map(|key| key.as_str()).collect();
        text.push_str("kept the local value of settings the bundle would have weakened: ");
        text.push_str(&keys.join(", "));
        text.push('\n');
    }
    text
}

/// Text for a bundle that cannot be used.
pub(crate) const fn bundle_failure(failure: BundleFailure) -> &'static str {
    match failure {
        BundleFailure::NotABundle => "this file is not a rustymem migration bundle",
        BundleFailure::UnsupportedFormat => {
            "this bundle was made by a newer rustymem or uses settings this build does not accept; update rustymem"
        }
        BundleFailure::WrongPassphraseOrDamaged => {
            "wrong passphrase, or the bundle file is damaged"
        }
        BundleFailure::DatabaseImage => {
            "the database inside the bundle is damaged or not supported"
        }
        BundleFailure::SecretsMismatch => {
            "the bundle's secrets do not match the credentials its database says have one; nothing was changed"
        }
    }
}
