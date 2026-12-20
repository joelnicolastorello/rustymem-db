//! Reader of Claude Code transcripts (one JSON object per line).

use std::collections::HashSet;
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
        let lines: Vec<(usize, Option<Value>)> =
            line_starts(buffer.get(..complete).unwrap_or_default());
        let values: Vec<&Value> = lines.iter().filter_map(|(_, line)| line.as_ref()).collect();
        let succeeded = succeeded_calls(&values);
        // The newest call still waiting for its result is read again next time, so a save whose
        // result lands in the next read is still seen as one.
        let held = waiting_call(&lines, &values);
        let counted = held.map_or(lines.len(), |(index, _)| index);
        let activity = lines[..counted]
            .iter()
            .filter_map(|(_, line)| line.as_ref())
            .fold(Activity::default(), |sum, line| {
                count_line(sum, line, &succeeded)
            });
        let consumed = held.map_or(consumed, |(_, at)| u64::try_from(at).unwrap_or(u64::MAX));
        Ok(TranscriptDelta {
            activity,
            next_offset: start.saturating_add(consumed),
        })
    }
}

/// Each complete line with where it starts in the read bytes, parsed when it is JSON.
fn line_starts(bytes: &[u8]) -> Vec<(usize, Option<Value>)> {
    let mut start = 0;
    let mut lines = Vec::new();
    for line in bytes.split(|byte| *byte == b'\n') {
        if !line.is_empty() {
            lines.push((start, serde_json::from_slice(line).ok()));
        }
        start += line.len() + 1;
    }
    lines
}

/// The index and start of the last line with tool calls when one of its calls has an id and no
/// result yet in the lines read.
fn waiting_call(lines: &[(usize, Option<Value>)], values: &[&Value]) -> Option<(usize, usize)> {
    let answered: HashSet<&str> = values
        .iter()
        .flat_map(|line| items(line))
        .filter(|item| item["type"] == "tool_result")
        .filter_map(|item| item["tool_use_id"].as_str())
        .collect();
    let (index, (start, line)) = lines.iter().enumerate().rev().find(|(_, (_, line))| {
        line.as_ref()
            .is_some_and(|line| items(line).iter().any(|item| item["type"] == "tool_use"))
    })?;
    let waiting = items(line.as_ref()?)
        .iter()
        .filter(|item| item["type"] == "tool_use")
        .filter_map(|item| item["id"].as_str())
        .any(|id| !answered.contains(id));
    waiting.then_some((index, *start))
}

/// The content items of one transcript line; none for lines without a message.
fn items(line: &Value) -> &[Value] {
    line.pointer("/message/content")
        .and_then(Value::as_array)
        .map_or(&[], Vec::as_slice)
}

/// The ids of tool calls whose result came back without an error.
fn succeeded_calls<'a>(lines: &[&'a Value]) -> HashSet<&'a str> {
    lines
        .iter()
        .flat_map(|line| items(line))
        .filter(|item| item["type"] == "tool_result" && item["is_error"] != true)
        .filter_map(|item| item["tool_use_id"].as_str())
        .collect()
}

/// Adds the tool calls of one line; lines that are not assistant messages add nothing.
fn count_line(activity: Activity, line: &Value, succeeded: &HashSet<&str>) -> Activity {
    items(line)
        .iter()
        .filter(|item| item["type"] == "tool_use")
        .fold(activity, |sum, item| {
            sum.with_call(ToolCall {
                name: item["name"].as_str().unwrap_or_default(),
                command: item.pointer("/input/command").and_then(Value::as_str),
                confirmed: item["id"].as_str().is_some_and(|id| succeeded.contains(id)),
            })
        })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    const CALL: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","name":"Bash","input":{"command":"cargo build"}}]}}"#;
    const SAVE: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"s1","name":"Bash","input":{"command":"rustymem add a"}}]}}"#;
    const SAVED: &str = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"s1","content":"saved"}]}}"#;
    const FAILED: &str = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"s1","is_error":true,"content":"exit 1"}]}}"#;

    #[test]
    fn counts_complete_lines_and_resumes_from_the_offset() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{CALL}\n{{\"type\":\"user\"}}\n{SAVE}\n{SAVED}").unwrap();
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
    fn a_save_counts_only_when_its_result_came_back_without_an_error() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{CALL}\n{SAVE}\n{FAILED}").unwrap();
        let failed = JsonlTranscripts::new().read_since(file.path(), 0).unwrap();
        assert_eq!(failed.activity.calls_after_save(), None);
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{CALL}\n{SAVE}").unwrap();
        let unanswered = JsonlTranscripts::new().read_since(file.path(), 0).unwrap();
        assert_eq!(unanswered.activity.calls_after_save(), None);
    }

    #[test]
    fn a_save_whose_result_comes_in_the_next_read_still_counts() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{CALL}\n{SAVE}").unwrap();
        let reader = JsonlTranscripts::new();
        let first = reader.read_since(file.path(), 0).unwrap();
        assert_eq!(first.activity.calls(), 1);
        writeln!(file, "{SAVED}\n{CALL}").unwrap();
        let second = reader.read_since(file.path(), first.next_offset).unwrap();
        assert_eq!(second.activity.calls_after_save(), Some(1));
        assert_eq!(second.activity.calls(), 2);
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
