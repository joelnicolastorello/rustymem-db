//! Reading memory folders and import maps.

use std::fs::{self, File};
use std::io::Read;
use std::path::Path;

use rustymem_application::{AppError, MemorySource, RawMapping, RawMemory};

use super::MarkdownFiles;
use super::front_matter::{parse, split};

const MAX_FILE_BYTES: u64 = 1024 * 1024;
const SKIPPED_FILES: [&str; 1] = ["MEMORY.md"];

/// Converts an input or output error.
fn failure(path: &Path) -> impl Fn(std::io::Error) -> AppError + '_ {
    move |error| AppError::Files {
        detail: format!("{}: {error}", path.display()),
    }
}

/// Reads a whole file of at most 1 MiB as UTF-8; a longer file or one with bytes that are not
/// UTF-8 is refused with its name, never cut or changed.
fn read_text(path: &Path) -> Result<String, AppError> {
    let mut bytes = Vec::new();
    File::open(path)
        .and_then(|file| file.take(MAX_FILE_BYTES + 1).read_to_end(&mut bytes))
        .map_err(failure(path))?;
    if u64::try_from(bytes.len()).unwrap_or(u64::MAX) > MAX_FILE_BYTES {
        return Err(AppError::Files {
            detail: format!("{}: larger than 1 MiB, not imported", path.display()),
        });
    }
    String::from_utf8(bytes).map_err(|_| AppError::Files {
        detail: format!("{}: not UTF-8 text, not imported", path.display()),
    })
}

/// Builds a raw memory from a file; without a `name` field the file name is used.
fn raw_memory(path: &Path, file_name: &str) -> Result<RawMemory, AppError> {
    let text = read_text(path)?;
    let (block, body) = split(&text);
    let fields = match block.map(parse).transpose() {
        Ok(fields) => fields.unwrap_or_default(),
        Err(key) => {
            return Err(AppError::Files {
                detail: format!("{}: front matter repeats the key `{key}`", path.display()),
            });
        }
    };
    let stem = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or_default();
    Ok(RawMemory {
        file: file_name.to_owned(),
        name: fields.name.or_else(|| Some(stem.to_owned())),
        description: fields.description,
        kind: fields.kind,
        topic: fields.topic,
        pinned: fields.pinned,
        archived: fields.archived,
        body: body.to_owned(),
    })
}

impl MemorySource for MarkdownFiles {
    // Regular `.md` files only, sorted by name; links, folders and `MEMORY.md` are skipped.
    fn read_dir(&self, dir: &Path) -> Result<Vec<RawMemory>, AppError> {
        let mut paths = Vec::new();
        for entry in fs::read_dir(dir).map_err(failure(dir))? {
            let path = entry.map_err(failure(dir))?.path();
            let metadata = fs::symlink_metadata(&path).map_err(failure(&path))?;
            let is_markdown = path.extension().is_some_and(|extension| extension == "md");
            if metadata.is_file() && is_markdown {
                paths.push(path);
            }
        }
        paths.sort();
        let mut memories = Vec::new();
        for path in paths {
            let file_name = path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default();
            if !SKIPPED_FILES.contains(&file_name) {
                memories.push(raw_memory(&path, file_name)?);
            }
        }
        Ok(memories)
    }

    // Lines `name topic [pin]`, separated by spaces or tabs; `#` starts a comment.
    fn read_mapping(&self, file: &Path) -> Result<Vec<RawMapping>, AppError> {
        let text = read_text(file)?;
        let mut mapping = Vec::new();
        for (number, line) in text.lines().enumerate() {
            let line = line.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let fields: Vec<&str> = line.split_whitespace().collect();
            let (Some(name), Some(topic)) = (fields.first(), fields.get(1)) else {
                return Err(AppError::Files {
                    detail: format!(
                        "{} line {}: expected name and topic",
                        file.display(),
                        number + 1
                    ),
                });
            };
            mapping.push(RawMapping {
                name: (*name).to_owned(),
                topic: (*topic).to_owned(),
                pinned: fields.get(2) == Some(&"pin"),
            });
        }
        Ok(mapping)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_over_the_limit_or_not_utf8_is_refused_not_cut() {
        let dir = tempfile::tempdir().unwrap();
        let exact = dir.path().join("exact.md");
        fs::write(&exact, vec![b'a'; 1024 * 1024]).unwrap();
        assert_eq!(read_text(&exact).unwrap().len(), 1024 * 1024);
        let long = dir.path().join("long.md");
        let mut text = b"Start".to_vec();
        text.extend(vec![b' '; 1024 * 1024]);
        text.extend(b"End");
        fs::write(&long, text).unwrap();
        assert!(matches!(read_text(&long), Err(AppError::Files { .. })));
        let latin = dir.path().join("latin.md");
        fs::write(&latin, b"caf\xe9").unwrap();
        assert!(matches!(read_text(&latin), Err(AppError::Files { .. })));
    }

    #[test]
    fn a_file_with_a_repeated_key_names_it_and_default_fields_leave_the_body() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(
            dir.path().join("dup.md"),
            "---\npinned: true\npinned: false\n---\nB\n",
        )
        .unwrap();
        let Err(AppError::Files { detail }) = MarkdownFiles.read_dir(dir.path()) else {
            panic!("a repeated key must be refused");
        };
        assert!(detail.contains("repeats the key `pinned`"), "{detail}");
        fs::remove_file(dir.path().join("dup.md")).unwrap();
        fs::write(
            dir.path().join("plain.md"),
            "---\npinned: false\nstatus: active\n---\nB\n",
        )
        .unwrap();
        let memories = MarkdownFiles.read_dir(dir.path()).unwrap();
        assert_eq!(memories[0].body, "B\n");
        assert_eq!(memories[0].name.as_deref(), Some("plain"));
    }
}
