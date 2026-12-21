//! Writing an export folder: one file per memory plus topic and credential lists.

use std::fs;
use std::io::{ErrorKind, Write};
use std::path::Path;

use rustymem_application::{AppError, Entity, ExportBundle, MemorySink, TopicSummary};
use rustymem_domain::{Credential, Description, Host, Memory, SecretState, Username};

use super::MarkdownFiles;
use super::front_matter::quote;
use crate::private_files::{create_private_dirs, create_private_file, private_temp_dir};

/// Converts an input or output error.
fn failure(path: &Path) -> impl Fn(std::io::Error) -> AppError + '_ {
    move |error| AppError::Files {
        detail: format!("{}: {error}", path.display()),
    }
}

/// Creates a new file readable only by the user and writes the text; never over a file.
fn write_new(path: &Path, text: &str) -> Result<(), AppError> {
    let mut file = create_private_file(path).map_err(failure(path))?;
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(failure(path))
}

/// A memory as a Markdown file that the importer reads back unchanged.
fn memory_file(memory: &Memory) -> String {
    let pinned = if memory.pin.is_pinned() {
        "pinned: true\n"
    } else {
        ""
    };
    let archived = if memory.status.is_archived() {
        "status: archived\n"
    } else {
        ""
    };
    format!(
        "---\nname: {}\ndescription: {}\ntype: {}\ntopic: {}\n{pinned}{archived}---\n\n{}\n",
        memory.name.as_str(),
        quote(memory.description.as_str()),
        memory.kind.as_str(),
        memory.topic.as_str(),
        memory.body.as_str()
    )
}

/// One line per topic.
fn topics_file(topics: &[TopicSummary]) -> String {
    let lines: Vec<String> = topics
        .iter()
        .map(|topic| {
            let description = topic.description.as_ref().map_or("", Description::as_str);
            format!(
                "- {} ({} memories, {} credentials): {description}",
                topic.name.as_str(),
                topic.memories,
                topic.credentials
            )
        })
        .collect();
    format!("# Topics\n\n{}\n", lines.join("\n"))
}

/// One line per credential, never with its secret.
fn credentials_file(credentials: &[Credential]) -> String {
    let lines: Vec<String> = credentials.iter().map(credential_line).collect();
    format!(
        "# Credentials (secrets stay in the system keychain)\n\n{}\n",
        lines.join("\n")
    )
}

/// A credential as `- name [topic] kind=... host=... port=... user=... secret=yes|no note=...`.
fn credential_line(credential: &Credential) -> String {
    let field = |value: Option<&str>| value.unwrap_or("-").to_owned();
    let port = credential
        .port
        .map_or_else(|| "-".to_owned(), |port| port.get().to_string());
    let secret = if credential.secret == SecretState::Stored {
        "yes"
    } else {
        "no"
    };
    format!(
        "- {} [{}] kind={} host={} port={port} user={} secret={secret} note={}",
        credential.name.as_str(),
        credential.topic.as_str(),
        credential.kind.as_str(),
        field(credential.host.as_ref().map(Host::as_str)),
        field(credential.username.as_ref().map(Username::as_str)),
        field(credential.note.as_ref().map(Description::as_str)),
    )
}

/// Whether the folder exists and holds anything.
fn holds_files(dir: &Path) -> Result<bool, AppError> {
    match fs::read_dir(dir) {
        Ok(mut entries) => Ok(entries.next().is_some()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(false),
        Err(error) => Err(failure(dir)(error)),
    }
}

/// The error for a destination that holds files.
fn occupied(dir: &Path) -> AppError {
    AppError::AlreadyExists {
        entity: Entity::Folder,
        name: dir.display().to_string(),
    }
}

/// Writes the whole bundle into a staging folder; returns how many files it holds.
fn stage(staging: &Path, bundle: &ExportBundle) -> Result<u32, AppError> {
    let memories_dir = staging.join("memories");
    create_private_dirs(&memories_dir).map_err(failure(&memories_dir))?;
    let mut written = 0_u32;
    for memory in &bundle.memories {
        let path = memories_dir.join(format!("{}.md", memory.name.as_str()));
        write_new(&path, &memory_file(memory))?;
        written += 1;
    }
    write_new(&staging.join("topics.md"), &topics_file(&bundle.topics))?;
    write_new(
        &staging.join("credentials.md"),
        &credentials_file(&bundle.credentials),
    )?;
    Ok(written + 2)
}

/// Moves the staged folder to `dir`, which is absent or empty; a destination that fills up
/// meanwhile makes the move fail and leaves the other export untouched.
fn publish(staging: &Path, dir: &Path) -> Result<(), AppError> {
    if let Err(error) = fs::remove_dir(dir)
        && error.kind() != ErrorKind::NotFound
    {
        return Err(if holds_files(dir)? {
            occupied(dir)
        } else {
            failure(dir)(error)
        });
    }
    fs::rename(staging, dir).map_err(|error| {
        if matches!(holds_files(dir), Ok(true)) {
            occupied(dir)
        } else {
            failure(dir)(error)
        }
    })
}

impl MemorySink for MarkdownFiles {
    // Stages the bundle in a private folder next to `dir` and renames it into place, so an
    // export is whole or absent and never mixes with another; a folder with files is refused.
    fn write(&self, dir: &Path, bundle: &ExportBundle) -> Result<u32, AppError> {
        if holds_files(dir)? {
            return Err(occupied(dir));
        }
        let parent = match dir.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent,
            _ => Path::new("."),
        };
        create_private_dirs(parent).map_err(failure(parent))?;
        let staging =
            private_temp_dir(".rustymem-export.", Some(parent)).map_err(failure(parent))?;
        let files = stage(staging.path(), bundle)?;
        publish(staging.path(), dir)?;
        drop(staging.keep());
        Ok(files)
    }
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{Body, MemoryKind, MemoryName, Pin, Status, Timestamp, TopicName};

    use super::*;

    // A bundle with these memory names and nothing else.
    fn bundle(names: &[&str]) -> ExportBundle {
        let at = Timestamp::from_unix_seconds(1);
        let memories = names
            .iter()
            .map(|name| Memory {
                name: MemoryName::new(name).unwrap(),
                topic: TopicName::new("infra").unwrap(),
                kind: MemoryKind::Reference,
                description: Description::new("note").unwrap(),
                body: Body::new("text").unwrap(),
                pin: Pin::Normal,
                status: Status::Active,
                created: at,
                updated: at,
            })
            .collect();
        ExportBundle {
            memories,
            topics: Vec::new(),
            credentials: Vec::new(),
        }
    }

    // The names inside a folder, sorted.
    fn names(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = fs::read_dir(dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }

    #[cfg(unix)]
    #[test]
    fn an_export_is_private_to_the_user_and_leaves_no_temporary_file() {
        use std::os::unix::fs::PermissionsExt;
        // The permission bits of a path.
        let mode = |path: &Path| fs::metadata(path).unwrap().permissions().mode() & 0o777;
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("export");
        MarkdownFiles.write(&out, &bundle(&["one"])).unwrap();
        assert_eq!(mode(&out), 0o700);
        assert_eq!(mode(&out.join("memories")), 0o700);
        assert_eq!(mode(&out.join("memories").join("one.md")), 0o600);
        assert_eq!(mode(&out.join("credentials.md")), 0o600);
        assert_eq!(mode(&out.join("topics.md")), 0o600);
        assert_eq!(names(&out), ["credentials.md", "memories", "topics.md"]);
        assert_eq!(names(dir.path()), ["export"]);
    }

    #[test]
    fn a_second_export_to_the_same_folder_fails_and_keeps_the_first_whole() {
        let dir = tempfile::tempdir().unwrap();
        let out = dir.path().join("export");
        assert_eq!(MarkdownFiles.write(&out, &bundle(&["one"])).unwrap(), 3);
        let again = MarkdownFiles.write(&out, &bundle(&["two"]));
        assert!(matches!(again, Err(AppError::AlreadyExists { .. })));
        assert_eq!(names(&out.join("memories")), ["one.md"]);
        assert_eq!(names(dir.path()), ["export"]);
    }

    #[test]
    fn publishing_over_a_folder_that_filled_up_meanwhile_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let staging = dir.path().join("staging");
        fs::create_dir(&staging).unwrap();
        fs::write(staging.join("mine.md"), "mine").unwrap();
        let out = dir.path().join("export");
        fs::create_dir(&out).unwrap();
        fs::write(out.join("other.md"), "other").unwrap();
        assert!(matches!(
            publish(&staging, &out),
            Err(AppError::AlreadyExists { .. })
        ));
        assert_eq!(names(&out), ["other.md"]);
    }

    #[test]
    fn an_empty_existing_folder_is_filled_and_a_failure_midway_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let empty = dir.path().join("empty");
        fs::create_dir(&empty).unwrap();
        MarkdownFiles.write(&empty, &bundle(&["one"])).unwrap();
        assert_eq!(names(&empty), ["credentials.md", "memories", "topics.md"]);
        // The same name twice fails on the second file, after the first was written.
        let broken = dir.path().join("broken");
        let failed = MarkdownFiles.write(&broken, &bundle(&["same", "same"]));
        assert!(matches!(failed, Err(AppError::Files { .. })));
        assert!(!broken.exists());
        assert_eq!(names(dir.path()), ["empty"]);
        // A failure into an existing empty folder leaves it empty and retryable.
        let retry = dir.path().join("retry");
        fs::create_dir(&retry).unwrap();
        assert!(MarkdownFiles.write(&retry, &bundle(&["a", "a"])).is_err());
        assert_eq!(names(&retry), Vec::<String>::new());
        MarkdownFiles.write(&retry, &bundle(&["a"])).unwrap();
    }
}
