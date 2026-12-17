//! Writing an export folder: one file per memory plus topic and credential lists.

use std::fs;
use std::io::ErrorKind;
use std::path::Path;

use rustymem_application::{AppError, Entity, ExportBundle, MemorySink, TopicSummary};
use rustymem_domain::{Credential, Description, Host, Memory, SecretState, Username};

use super::MarkdownFiles;
use super::front_matter::quote;

/// Converts an input or output error.
fn failure(path: &Path) -> impl Fn(std::io::Error) -> AppError + '_ {
    move |error| AppError::Files {
        detail: format!("{}: {error}", path.display()),
    }
}

/// Writes through a temporary file in the same folder and renames it, so readers never see half.
fn write_atomically(path: &Path, text: &str) -> Result<(), AppError> {
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text).map_err(failure(&temporary))?;
    fs::rename(&temporary, path).map_err(failure(path))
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

impl MemorySink for MarkdownFiles {
    // Refuses a folder with files, so an export never mixes with an older one.
    fn write(&self, dir: &Path, bundle: &ExportBundle) -> Result<u32, AppError> {
        if holds_files(dir)? {
            return Err(AppError::AlreadyExists {
                entity: Entity::Folder,
                name: dir.display().to_string(),
            });
        }
        let memories_dir = dir.join("memories");
        fs::create_dir_all(&memories_dir).map_err(failure(&memories_dir))?;
        let mut written = 0_u32;
        for memory in &bundle.memories {
            let path = memories_dir.join(format!("{}.md", memory.name.as_str()));
            write_atomically(&path, &memory_file(memory))?;
            written += 1;
        }
        write_atomically(&dir.join("topics.md"), &topics_file(&bundle.topics))?;
        write_atomically(
            &dir.join("credentials.md"),
            &credentials_file(&bundle.credentials),
        )?;
        Ok(written + 2)
    }
}
