//! The folder that holds the agent's socket: private when new, and trusted only when it is ours.

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use rustix::process::getuid;
use rustymem_application::AppError;

use crate::private_files::create_private_dirs;

/// Creates the folder (new ones are `0700`, whatever the umask) and refuses one that is not a
/// folder, belongs to another user or can be written by group or others, so nobody else can
/// swap the socket that is about to be published.
pub(super) fn prepare_socket_folder(folder: &Path) -> Result<(), AppError> {
    let failed = |detail: String| AppError::Files {
        detail: format!("{}: {detail}", folder.display()),
    };
    create_private_dirs(folder).map_err(|error| failed(error.to_string()))?;
    let metadata = std::fs::metadata(folder).map_err(|error| failed(error.to_string()))?;
    if !metadata.is_dir() {
        return Err(failed("not a folder".to_owned()));
    }
    if metadata.uid() != getuid().as_raw() {
        return Err(failed("the folder belongs to another user".to_owned()));
    }
    if metadata.permissions().mode() & 0o022 != 0 {
        return Err(failed(
            "the folder can be written by its group or by others".to_owned(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    // The permission bits of a path.
    fn mode(path: &Path) -> u32 {
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn a_new_folder_and_its_new_parents_are_private() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("data").join("agent");
        prepare_socket_folder(&folder).unwrap();
        assert_eq!(mode(&folder), 0o700);
        assert_eq!(mode(&dir.path().join("data")), 0o700);
    }

    #[test]
    fn an_own_folder_that_others_can_read_is_kept_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(0o755)).unwrap();
        prepare_socket_folder(dir.path()).unwrap();
        assert_eq!(mode(dir.path()), 0o755);
    }

    #[test]
    fn a_folder_others_can_write_to_is_refused_untouched() {
        let dir = tempfile::tempdir().unwrap();
        for open in [0o777, 0o770, 0o707] {
            std::fs::set_permissions(dir.path(), std::fs::Permissions::from_mode(open)).unwrap();
            let refused = prepare_socket_folder(dir.path());
            assert!(matches!(refused, Err(AppError::Files { .. })), "{open:o}");
            assert_eq!(mode(dir.path()), open);
        }
    }

    #[test]
    fn a_file_in_place_of_the_folder_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("agent");
        std::fs::write(&file, "x").unwrap();
        assert!(prepare_socket_folder(&file).is_err());
    }
}
