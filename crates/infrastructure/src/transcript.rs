//! Reader of Claude Code transcripts (one JSON object per line).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use rustymem_application::{AppError, TranscriptDelta, TranscriptReader};
use serde_json::Value;

const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;
const WRITE_VERBS: [&str; 5] = ["add", "append", "edit", "import", "cred"];

/// Counts tool calls and `rustymem` writes in new transcript lines.
pub struct JsonlTranscripts;

impl TranscriptReader for JsonlTranscripts {
    // Reads complete lines after the offset, at most 16 MiB per call; a shorter file starts over.
    fn read_since(&self, path: &Path, offset: u64) -> Result<TranscriptDelta, AppError> {
        let failure = |error: std::io::Error| AppError::Files {
            detail: error.to_string(),
        };
        let mut file = File::open(path).map_err(failure)?;
        let length = file.metadata().map_err(failure)?.len();
        let start = if offset > length { 0 } else { offset };
        file.seek(SeekFrom::Start(start)).map_err(failure)?;
        let mut buffer = Vec::new();
        file.take(MAX_READ_BYTES)
            .read_to_end(&mut buffer)
            .map_err(failure)?;
        let complete = buffer
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);
        let consumed = u64::try_from(complete).map_err(|_| AppError::Files {
            detail: "transcript chunk too large".to_owned(),
        })?;
        let mut delta = TranscriptDelta {
            next_offset: start + consumed,
            ..TranscriptDelta::default()
        };
        let lines = buffer.get(..complete).unwrap_or_default();
        for line in lines.split(|byte| *byte == b'\n') {
            count_line(line, &mut delta);
        }
        Ok(delta)
    }
}

/// Adds the tool calls of one line; lines that are not assistant messages are ignored.
fn count_line(line: &[u8], delta: &mut TranscriptDelta) {
    let Ok(value) = serde_json::from_slice::<Value>(line) else {
        return;
    };
    let Some(content) = value.pointer("/message/content").and_then(Value::as_array) else {
        return;
    };
    for item in content.iter().filter(|item| item["type"] == "tool_use") {
        delta.tool_calls = delta.tool_calls.saturating_add(1);
        let command = item
            .pointer("/input/command")
            .and_then(Value::as_str)
            .unwrap_or_default();
        if is_memory_write(command) {
            delta.memory_writes = delta.memory_writes.saturating_add(1);
        }
    }
}

/// Whether a shell command runs a writing `rustymem` subcommand.
fn is_memory_write(command: &str) -> bool {
    let words: Vec<&str> = command
        .split(|c: char| c.is_whitespace() || matches!(c, ';' | '&' | '|' | '(' | ')' | '`'))
        .filter(|word| !word.is_empty())
        .collect();
    words.windows(2).any(|pair| {
        let program = pair[0].rsplit(['/', '\\']).next().unwrap_or_default();
        let is_tool = program == "rustymem" || program == "rustymem.exe";
        is_tool && WRITE_VERBS.contains(&pair[1])
    })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn detects_writing_commands_only() {
        assert!(is_memory_write("rustymem add x -t y"));
        assert!(is_memory_write(
            "cd /tmp && ~/.local/bin/rustymem append x 'more'"
        ));
        assert!(!is_memory_write("rustymem find ssh"));
        assert!(!is_memory_write("echo rustymem"));
    }

    #[test]
    fn counts_complete_lines_and_resumes_from_the_offset() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let call = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"ls"}}]}}"#;
        let save = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"rustymem add a"}}]}}"#;
        writeln!(file, "{call}\n{{\"type\":\"user\"}}\n{save}").unwrap();
        write!(file, "{call}").unwrap();
        let first = JsonlTranscripts.read_since(file.path(), 0).unwrap();
        assert_eq!((first.tool_calls, first.memory_writes), (2, 1));
        writeln!(file).unwrap();
        let second = JsonlTranscripts
            .read_since(file.path(), first.next_offset)
            .unwrap();
        assert_eq!((second.tool_calls, second.memory_writes), (1, 0));
    }
}
