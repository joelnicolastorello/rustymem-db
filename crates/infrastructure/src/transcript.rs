//! Reader of Claude Code transcripts (one JSON object per line).

use std::collections::HashSet;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use rustymem_application::{AppError, TranscriptDelta, TranscriptReader};
use rustymem_domain::{Activity, ToolCall};
use serde_json::Value;

use crate::transcript_file::{assistant_folders, open_transcript};

const MAX_READ_BYTES: u64 = 16 * 1024 * 1024;

/// Most tool calls after a save still waiting for its result; past that the save is given up as
/// unconfirmed and the reader moves on, so a result that never comes cannot freeze the count.
const MAX_CALLS_AFTER_HELD_SAVE: usize = 8;

/// Feeds the tool calls of new transcript lines, with their shell commands, to the domain count.
pub struct JsonlTranscripts {
    max_read: u64,
    /// Where a transcript may be; `None` reads any regular file.
    roots: Option<Vec<PathBuf>>,
}

impl JsonlTranscripts {
    /// Reads at most 16 MiB per call, from any regular file (never through a final link).
    #[must_use]
    pub const fn new() -> Self {
        Self {
            max_read: MAX_READ_BYTES,
            roots: None,
        }
    }

    /// Like `new`, but only files inside the assistant's transcript folders: for a path that a
    /// sandboxed assistant chose, so it cannot make rustymem open any other file.
    #[must_use]
    pub fn in_assistant_folders() -> Self {
        Self {
            max_read: MAX_READ_BYTES,
            roots: Some(assistant_folders()),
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
        let mut file = open_transcript(path, self.roots.as_deref()).map_err(failure)?;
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
        // The oldest save still waiting for its result is read again next time, with every line
        // after it, so a save counts the same however the transcript is cut into reads. Nothing is
        // held when that would leave a full window where it started, or when more than
        // `MAX_CALLS_AFTER_HELD_SAVE` calls followed the save: the reader always moves on.
        let held = waiting_save(&lines, &values).filter(|(index, at)| {
            (*at > 0 || read < self.max_read)
                && calls_from(&lines, *index) <= MAX_CALLS_AFTER_HELD_SAVE
        });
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

/// The index and start of the first line with a memory save that has an id and no result yet
/// in the lines read; only a save's result changes the count.
fn waiting_save(lines: &[(usize, Option<Value>)], values: &[&Value]) -> Option<(usize, usize)> {
    let answered: HashSet<&str> = values
        .iter()
        .flat_map(|line| items(line))
        .filter(|item| item["type"] == "tool_result")
        .filter_map(|item| item["tool_use_id"].as_str())
        .collect();
    lines.iter().enumerate().find_map(|(index, (start, line))| {
        let waiting = items(line.as_ref()?).iter().any(|item| {
            let saves = ToolCall {
                name: item["name"].as_str().unwrap_or_default(),
                command: item.pointer("/input/command").and_then(Value::as_str),
                confirmed: false,
            }
            .saves_memory();
            item["type"] == "tool_use"
                && saves
                && item["id"].as_str().is_some_and(|id| !answered.contains(id))
        });
        waiting.then_some((index, *start))
    })
}

/// How many tool calls the lines from `index` on hold, the waiting save itself not counted.
fn calls_from(lines: &[(usize, Option<Value>)], index: usize) -> usize {
    let total: usize = lines
        .iter()
        .skip(index)
        .filter_map(|(_, line)| line.as_ref())
        .map(|line| {
            items(line)
                .iter()
                .filter(|item| item["type"] == "tool_use")
                .count()
        })
        .sum();
    total.saturating_sub(1)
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
    fn the_count_is_the_same_however_the_reads_are_cut() {
        const EDIT: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"e1","name":"Edit","input":{}}]}}"#;
        const EDITED: &str = r#"{"type":"user","message":{"content":[{"type":"tool_result","tool_use_id":"e1","content":"ok"}]}}"#;
        const LATER: &str = r#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"e2","name":"Edit","input":{}}]}}"#;
        let whole = tempfile::NamedTempFile::new().unwrap();
        writeln!(
            whole.as_file(),
            "{EDIT}\n{EDITED}\n{SAVE}\n{LATER}\n{SAVED}"
        )
        .unwrap();
        let reader = JsonlTranscripts::new();
        let together = reader.read_since(whole.path(), 0).unwrap();
        let mut split = tempfile::NamedTempFile::new().unwrap();
        writeln!(split, "{EDIT}\n{EDITED}\n{SAVE}\n{LATER}").unwrap();
        let first = reader.read_since(split.path(), 0).unwrap();
        writeln!(split, "{SAVED}").unwrap();
        let second = reader.read_since(split.path(), first.next_offset).unwrap();
        assert_eq!(together.activity.calls_after_save(), Some(1));
        assert_eq!(second.activity.calls_after_save(), Some(1));
        assert_eq!(
            first.activity.calls() + second.activity.calls(),
            together.activity.calls()
        );
    }

    #[test]
    fn a_save_without_a_result_stops_holding_after_a_few_later_calls() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let reader = JsonlTranscripts::new();
        writeln!(file, "{SAVE}").unwrap();
        for _ in 0..MAX_CALLS_AFTER_HELD_SAVE {
            writeln!(file, "{CALL}").unwrap();
        }
        // Still within the bound: held, so nothing moves.
        let held = reader.read_since(file.path(), 0).unwrap();
        assert_eq!((held.next_offset, held.activity.calls()), (0, 0));
        writeln!(file, "{CALL}").unwrap();
        // One call too many: the save is given up as unconfirmed and the reader moves on.
        let moved = reader.read_since(file.path(), 0).unwrap();
        assert!(moved.next_offset > 0);
        assert_eq!(moved.activity.calls(), 10);
        assert_eq!(moved.activity.calls_after_save(), None);
        let length = file.as_file().metadata().unwrap().len();
        assert_eq!(moved.next_offset, length);
        // The next read starts after everything and counts only what is new.
        writeln!(file, "{CALL}").unwrap();
        let next = reader.read_since(file.path(), moved.next_offset).unwrap();
        assert_eq!(next.activity.calls(), 1);
    }

    #[test]
    fn a_late_result_of_a_given_up_save_confirms_nothing_and_a_failed_one_neither() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let reader = JsonlTranscripts::new();
        writeln!(file, "{SAVE}").unwrap();
        for _ in 0..=MAX_CALLS_AFTER_HELD_SAVE {
            writeln!(file, "{CALL}").unwrap();
        }
        let moved = reader.read_since(file.path(), 0).unwrap();
        writeln!(file, "{SAVED}\n{CALL}").unwrap();
        let late = reader.read_since(file.path(), moved.next_offset).unwrap();
        assert_eq!(late.activity.calls(), 1);
        assert_eq!(late.activity.calls_after_save(), None);
        // A failed result inside the bound moves on without confirming.
        let mut failed = tempfile::NamedTempFile::new().unwrap();
        writeln!(failed, "{SAVE}\n{CALL}\n{FAILED}").unwrap();
        let delta = reader.read_since(failed.path(), 0).unwrap();
        assert_eq!(delta.activity.calls_after_save(), None);
        assert_eq!(delta.activity.calls(), 2);
        assert!(delta.next_offset > 0);
    }

    #[test]
    fn a_waiting_save_before_an_overlong_line_still_moves_on() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        writeln!(file, "{SAVE}\n{}", "x".repeat(400)).unwrap();
        let reader = JsonlTranscripts {
            max_read: 200,
            roots: None,
        };
        let first = reader.read_since(file.path(), 0).unwrap();
        assert!(first.next_offset > 0);
        let second = reader.read_since(file.path(), first.next_offset).unwrap();
        assert!(second.next_offset > first.next_offset);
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
        let reader = JsonlTranscripts {
            max_read: 200,
            roots: None,
        };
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

    #[test]
    fn a_confined_reader_refuses_a_path_outside_its_folders_and_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let projects = dir.path().join("projects");
        std::fs::create_dir(&projects).unwrap();
        let ours = projects.join("a.jsonl");
        std::fs::write(&ours, format!("{CALL}\n")).unwrap();
        let outside = dir.path().join("b.jsonl");
        std::fs::write(&outside, format!("{CALL}\n")).unwrap();
        let reader = JsonlTranscripts {
            max_read: MAX_READ_BYTES,
            roots: Some(vec![projects]),
        };
        assert_eq!(reader.read_since(&ours, 0).unwrap().activity.calls(), 1);
        assert!(reader.read_since(&outside, 0).is_err());
        #[cfg(unix)]
        {
            let link = dir.path().join("projects").join("link.jsonl");
            std::os::unix::fs::symlink(&outside, &link).unwrap();
            assert!(reader.read_since(&link, 0).is_err());
            assert!(JsonlTranscripts::new().read_since(&link, 0).is_err());
        }
    }
}
