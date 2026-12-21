//! Encrypted migration bundles: sealed with a passphrase and written as one private file.

mod payload;
mod seal;

use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Read, Write};
use std::path::Path;

use rustymem_application::{AppError, BundleFailure, Entity, MigrationArchive, MigrationPayload};
use rustymem_domain::Passphrase;

use seal::SealError;

const MAX_BUNDLE_BYTES: u64 = 2 * 1024 * 1024 * 1024;
/// Why a bundle over the limit is not written.
const TOO_LARGE: &str = "the bundle would be larger than 2 GiB, which `migrate import` refuses";

/// Reads and writes bundle files.
pub struct BundleFiles;

impl MigrationArchive for BundleFiles {
    // Encodes, seals and writes a new file; the plaintext buffer is wiped when it goes out of use.
    fn write(
        &self,
        file: &Path,
        payload: &MigrationPayload,
        passphrase: &Passphrase,
    ) -> Result<u64, AppError> {
        let plain = payload::encode(payload)?;
        // A bundle the reader would refuse is never written: checked before sealing and after.
        if !within_limit(plain.len(), MAX_BUNDLE_BYTES) {
            return Err(files(file, TOO_LARGE));
        }
        let sealed = seal::seal(&plain, passphrase.expose().as_bytes()).map_err(seal_failure)?;
        if !within_limit(sealed.len(), MAX_BUNDLE_BYTES) {
            return Err(files(file, TOO_LARGE));
        }
        write_new(file, &sealed)?;
        u64::try_from(sealed.len()).map_err(|_| files(file, "the bundle is too large"))
    }

    // Reads a bounded file, opens it and decodes the payload.
    fn read(&self, file: &Path, passphrase: &Passphrase) -> Result<MigrationPayload, AppError> {
        let sealed = read_limited(file)?;
        let plain = seal::open(&sealed, passphrase.expose().as_bytes()).map_err(seal_failure)?;
        payload::decode(&plain)
    }
}

/// Whether `len` bytes stay within `max`, the size the reader accepts.
fn within_limit(len: usize, max: u64) -> bool {
    u64::try_from(len).is_ok_and(|len| len <= max)
}

/// Creates the file (never over an existing one), private to the user, writes it all and syncs;
/// a failure after the file exists removes it.
fn write_new(file: &Path, bytes: &[u8]) -> Result<(), AppError> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    let mut handle = options.open(file).map_err(|error| match error.kind() {
        ErrorKind::AlreadyExists => AppError::AlreadyExists {
            entity: Entity::File,
            name: file.display().to_string(),
        },
        _ => files(file, &error.to_string()),
    })?;
    let written = handle
        .write_all(bytes)
        .and_then(|()| handle.sync_all())
        .map_err(|error| files(file, &error.to_string()));
    if written.is_err() {
        drop(handle);
        fs::remove_file(file).unwrap_or_default();
    }
    written
}

/// Reads a bundle file, refusing one over 2 GiB before and while reading.
fn read_limited(file: &Path) -> Result<Vec<u8>, AppError> {
    let mut handle = File::open(file).map_err(|error| match error.kind() {
        ErrorKind::NotFound => AppError::NotFound {
            entity: Entity::File,
            name: file.display().to_string(),
        },
        _ => files(file, &error.to_string()),
    })?;
    let size = handle
        .metadata()
        .map_err(|error| files(file, &error.to_string()))?
        .len();
    if size > MAX_BUNDLE_BYTES {
        return Err(AppError::Bundle(BundleFailure::NotABundle));
    }
    let mut bytes = Vec::with_capacity(usize::try_from(size).unwrap_or_default());
    (&mut handle)
        .take(MAX_BUNDLE_BYTES)
        .read_to_end(&mut bytes)
        .map_err(|error| files(file, &error.to_string()))?;
    Ok(bytes)
}

/// A file failure naming the path.
fn files(file: &Path, detail: &str) -> AppError {
    AppError::Files {
        detail: format!("{}: {detail}", file.display()),
    }
}

/// Maps a sealing failure to the application error.
fn seal_failure(error: SealError) -> AppError {
    match error {
        SealError::NotABundle => AppError::Bundle(BundleFailure::NotABundle),
        SealError::UnsupportedFormat => AppError::Bundle(BundleFailure::UnsupportedFormat),
        SealError::WrongPassphraseOrDamaged => {
            AppError::Bundle(BundleFailure::WrongPassphraseOrDamaged)
        }
        SealError::Random => AppError::Files {
            detail: "the system gave no random bytes".to_owned(),
        },
        SealError::KeyDerivation => AppError::Files {
            detail: "the key could not be derived (not enough memory?)".to_owned(),
        },
    }
}

#[cfg(test)]
mod tests {
    use rustymem_application::MigrationSecret;
    use rustymem_domain::{CredentialName, SecretValue};

    use super::*;

    #[test]
    fn the_writer_and_the_reader_share_one_size_limit() {
        assert!(within_limit(10, 10));
        assert!(!within_limit(11, 10));
        assert!(within_limit(
            usize::try_from(MAX_BUNDLE_BYTES).unwrap(),
            MAX_BUNDLE_BYTES
        ));
        assert!(!within_limit(
            usize::try_from(MAX_BUNDLE_BYTES + 1).unwrap(),
            MAX_BUNDLE_BYTES
        ));
    }

    fn payload() -> MigrationPayload {
        let mut database = b"SQLite format 3\0".to_vec();
        database.extend_from_slice(&[1; 64]);
        MigrationPayload {
            secrets: vec![MigrationSecret {
                name: CredentialName::new("box").unwrap(),
                secret: SecretValue::new("hunter2-hunter2").unwrap(),
            }],
            database,
        }
    }

    #[test]
    fn a_bundle_round_trips_through_a_private_file_and_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("out.bundle");
        let pass = Passphrase::new("correct horse battery").unwrap();
        let size = BundleFiles.write(&file, &payload(), &pass).unwrap();
        assert_eq!(size, fs::metadata(&file).unwrap().len());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(
                fs::metadata(&file).unwrap().permissions().mode() & 0o777,
                0o600
            );
        }
        let raw = fs::read(&file).unwrap();
        assert!(!raw.windows(7).any(|window| window == b"hunter2"));
        let back = BundleFiles.read(&file, &pass).unwrap();
        assert_eq!(back.secrets, payload().secrets);
        assert!(matches!(
            BundleFiles.write(&file, &payload(), &pass),
            Err(AppError::AlreadyExists {
                entity: Entity::File,
                ..
            })
        ));
        assert_eq!(fs::read(&file).unwrap(), raw);
    }

    #[test]
    fn a_wrong_passphrase_a_missing_file_and_a_foreign_file_fail_apart() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("out.bundle");
        let pass = Passphrase::new("correct horse battery").unwrap();
        BundleFiles.write(&file, &payload(), &pass).unwrap();
        let wrong = Passphrase::new("another long passphrase").unwrap();
        assert!(matches!(
            BundleFiles.read(&file, &wrong),
            Err(AppError::Bundle(BundleFailure::WrongPassphraseOrDamaged))
        ));
        assert!(matches!(
            BundleFiles.read(&dir.path().join("none"), &pass),
            Err(AppError::NotFound {
                entity: Entity::File,
                ..
            })
        ));
        let foreign = dir.path().join("notes.txt");
        fs::write(&foreign, vec![b'x'; 200]).unwrap();
        assert!(matches!(
            BundleFiles.read(&foreign, &pass),
            Err(AppError::Bundle(BundleFailure::NotABundle))
        ));
    }

    #[test]
    fn a_failed_write_leaves_no_partial_file() {
        let dir = tempfile::tempdir().unwrap();
        let missing_folder = dir.path().join("nope").join("out.bundle");
        let pass = Passphrase::new("correct horse battery").unwrap();
        assert!(
            BundleFiles
                .write(&missing_folder, &payload(), &pass)
                .is_err()
        );
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
