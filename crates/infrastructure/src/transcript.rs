//! Reader of Claude Code transcripts (one JSON object per line).

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use rustymem_application::{AppError, TranscriptDelta, TranscriptReader};
use rustymem_domain::{Activity, ToolCall};
use serde_json::Value;

const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;

/// Feeds the tool calls of new transcript lines, with their shell commands, to the domain count.
pub struct JsonlTranscripts {
    max_read: u64,
}

impl JsonlTranscripts {
    /// Reads at most 16 MiB per call.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            max_read: MAX_READ_BYTES,
        }
    }
}

impl Default for JsonlTranscripts {
    // Same as `new`.
    fn default() -> Self {
        Self::new()
    }
}

impl TranscriptReader for JsonlTranscripts {
    // Reads complete lines after the offset; a shorter file starts over, and one line longer than
    // the read limit is skipped instead of being read again at every stop.
    fn read_since(&self, path: &Path, offset: u64) -> Result<TranscriptDelta, AppError> {
        let failure = |error: std::io::Error| AppError::Files {
            detail: error.to_string(),
        };
        let mut file = File::open(path).map_err(failure)?;
        let length = file.metadata().map_err(failure)?.len();
        let start = if offset > length { 0 } else { offset };
        file.seek(SeekFrom::Start(start)).map_err(failure)?;
        let mut buffer = Vec::new();
        file.take(self.max_read)
            .read_to_end(&mut buffer)
            .map_err(failure)?;
        let read = u64::try_from(buffer.len()).unwrap_or(u64::MAX);
        let complete = buffer
            .iter()
            .rposition(|byte| *byte == b'\n')
            .map_or(0, |end| end + 1);
        let complete_bytes = u64::try_from(complete).unwrap_or(u64::MAX);
        let consumed = if complete == 0 && read >= self.max_read {
            read
        } else {
            complete_bytes
        };
        let activity = buffer
            .get(..complete)
            .unwrap_or_default()
            .split(|byte| *byte == b'\n')
            .fold(Activity::default(), count_line);
        Ok(TranscriptDelta {
            activity,
            next_offset: start.saturating_add(consumed),
        })
    }
}

/// Adds the tool calls of one line; lines that are not assistant messages are ignored.
fn count_line(activity: Activity, line: &[u8]) -> Activity {
    let Ok(value) = serde_json::from_slice::<Value>(line) else {
        return activity;
    };
    let Some(content) = value.pointer("/message/content").and_then(Value::as_array) else {
        return activity;
    };
    content
        .iter()
        .filter(|item| item["type"] == "tool_use")
        .fold(activity, |sum, item| {
            sum.with_call(ToolCall {
                name: item["name"].as_str().unwrap_or_default(),
                command: item.pointer("/input/command").and_then(Value::as_str),
            })
        })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const CALL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo build"}}]}}"#;
    const SAVE: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"rustymem add a"}}]}}"#;

    #[test]
    fn counts_complete_lines_and_resumes_from_the_offset() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{CALL}\n{{\"type\":\"user\"}}\n{SAVE}").unwrap();
        write!(file, "{CALL}").unwrap();
        let reader = JsonlTranscripts::new();
        let first = reader.read_since(file.path(), 0).unwrap();
        assert_eq!(first.activity.calls(), 2);
        assert_eq!(first.activity.calls_after_save(), Some(0));
        writeln!(file).unwrap();
        let second = reader.read_since(file.path(), first.next_offset).unwrap();
        assert_eq!(second.activity.calls(), 1);
        assert_eq!(second.activity.calls_after_save(), None);
    }

    #[test]
    fn reads_and_unnamed_calls_are_not_work() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let read = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Read","input":{"file_path":"/a"}},{"type":"tool_use","input":{"command":"cargo build"}},{"type":"tool_use","name":"Edit","input":{}}]}}"#;
        writeln!(file, "{read}\n{CALL}").unwrap();
        let delta = JsonlTranscripts::new().read_since(file.path(), 0).unwrap();
        assert_eq!(delta.activity.calls(), 2);
    }

    #[test]
    fn a_line_longer_than_the_limit_is_skipped() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{}\n{CALL}", "x".repeat(300)).unwrap();
        let reader = JsonlTranscripts { max_read: 200 };
        let first = reader.read_since(file.path(), 0).unwrap();
        assert_eq!((first.activity.calls(), first.next_offset), (0, 200));
        let mut offset = first.next_offset;
        let mut calls = 0;
        for _ in 0..3 {
            let delta = reader.read_since(file.path(), offset).unwrap();
            calls += delta.activity.calls();
            offset = delta.next_offset;
        }
        assert_eq!(calls, 1);
    }
}
