//! Opens a transcript only when it is a regular file in the assistant's own folders.

use std::fs::{File, OpenOptions};
use std::io::{Error, ErrorKind};
use std::path::{Path, PathBuf};

/// The folders where the assistant keeps its transcripts: `projects` inside its configuration
/// folder (`CLAUDE_CONFIG_DIR`, else `.claude` in the home folder); none when there is no home.
pub(crate) fn assistant_folders() -> Vec<PathBuf> {
    let config = std::env::var_os("CLAUDE_CONFIG_DIR")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| directories::BaseDirs::new().map(|dirs| dirs.home_dir().join(".claude")));
    config
        .map(|folder| folder.join("projects"))
        .into_iter()
        .collect()
}

/// Opens `path` for reading without following a link at its end and without waiting on a pipe
/// or a device; refuses anything that is not a regular file and, with `roots`, any file whose
/// real location is outside every one of them.
pub(crate) fn open_transcript(path: &Path, roots: Option<&[PathBuf]>) -> std::io::Result<File> {
    let refused = |what: &str| Error::new(ErrorKind::InvalidInput, what.to_owned());
    if !std::fs::symlink_metadata(path)?.is_file() {
        return Err(refused("the transcript is not a regular file"));
    }
    let real = match roots {
        None => path.to_path_buf(),
        Some(roots) => {
            let real = path.canonicalize()?;
            let inside = roots
                .iter()
                .filter_map(|root| root.canonicalize().ok())
                .any(|root| real.starts_with(root));
            if !inside {
                return Err(refused("the transcript is outside the assistant's folders"));
            }
            real
        }
    };
    let file = options().open(&real)?;
    if !file.metadata()?.is_file() {
        return Err(refused("the transcript is not a regular file"));
    }
    Ok(file)
}

// Read-only options that never follow a final link and never block opening a pipe.
fn options() -> OpenOptions {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        let flags = rustix::fs::OFlags::NOFOLLOW | rustix::fs::OFlags::NONBLOCK;
        options.custom_flags(i32::try_from(flags.bits()).unwrap_or(0));
    }
    options
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_regular_file_opens_and_a_missing_one_fails() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.jsonl");
        std::fs::write(&file, "{}\n").unwrap();
        assert!(open_transcript(&file, None).is_ok());
        assert!(open_transcript(&dir.path().join("b.jsonl"), None).is_err());
        assert!(open_transcript(dir.path(), None).is_err(), "a folder");
    }

    #[test]
    fn with_roots_only_files_inside_them_open() {
        let dir = tempfile::tempdir().unwrap();
        let inside = dir.path().join("projects");
        std::fs::create_dir(&inside).unwrap();
        let ours = inside.join("a.jsonl");
        let other = dir.path().join("other.jsonl");
        std::fs::write(&ours, "{}\n").unwrap();
        std::fs::write(&other, "{}\n").unwrap();
        let roots = [inside.clone()];
        assert!(open_transcript(&ours, Some(&roots)).is_ok());
        assert!(open_transcript(&other, Some(&roots)).is_err());
        let sneaky = inside.join("..").join("other.jsonl");
        assert!(open_transcript(&sneaky, Some(&roots)).is_err());
        assert!(open_transcript(&ours, Some(&[])).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn a_link_is_refused_even_when_it_points_inside_the_roots() {
        let dir = tempfile::tempdir().unwrap();
        let real = dir.path().join("a.jsonl");
        std::fs::write(&real, "{}\n").unwrap();
        let link = dir.path().join("link.jsonl");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        let roots = [dir.path().to_path_buf()];
        assert!(open_transcript(&link, None).is_err());
        assert!(open_transcript(&link, Some(&roots)).is_err());
        assert!(open_transcript(&real, Some(&roots)).is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_is_refused_without_waiting_for_a_writer() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("pipe.jsonl");
        let made = std::process::Command::new("/usr/bin/mkfifo")
            .arg(&pipe)
            .status()
            .unwrap();
        assert!(made.success());
        let (done, ended) = std::sync::mpsc::channel();
        let path = pipe.clone();
        std::thread::spawn(move || {
            done.send(open_transcript(&path, None).is_err()).ok();
        });
        assert_eq!(
            ended.recv_timeout(std::time::Duration::from_secs(5)),
            Ok(true)
        );
    }
}
