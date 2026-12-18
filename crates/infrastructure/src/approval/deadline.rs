//! Runs a dialog program for a limited time: one still open when the time runs out is killed,
//! which the dialogs count as a refusal.

use std::io::Read;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// How often a running dialog is checked.
const CHECK_EVERY: Duration = Duration::from_millis(100);

/// How a dialog program ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum DialogRun {
    /// It closed by itself with this exit code (none when a signal ended it) and printed this
    /// text, trimmed.
    Closed(Option<i32>, String),
    /// It was still open when the time ran out, so it was killed.
    TimedOut,
}

/// Starts the program with no input, waits for it at most `limit` and kills it after that;
/// `None` when it cannot be started or watched.
pub(super) fn run_within(command: &mut Command, limit: Duration) -> Option<DialogRun> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                return Some(DialogRun::Closed(status.code(), printed(&mut child)));
            }
            Ok(None) if started.elapsed() < limit => std::thread::sleep(CHECK_EVERY),
            Ok(None) => {
                stop(&mut child);
                return Some(DialogRun::TimedOut);
            }
            Err(_) => {
                stop(&mut child);
                return None;
            }
        }
    }
}

/// What the program printed, trimmed; a failed read gives nothing. Dialogs print one word, far
/// less than a pipe holds, so it is read after the program has closed.
fn printed(child: &mut Child) -> String {
    let mut bytes = Vec::new();
    if let Some(mut output) = child.stdout.take()
        && output.read_to_end(&mut bytes).is_err()
    {
        bytes.clear();
    }
    String::from_utf8_lossy(&bytes).trim().to_owned()
}

/// Kills the program and reaps it; one that cannot be killed is never waited for.
fn stop(child: &mut Child) {
    if child.kill().is_ok() {
        // The answer is already decided; waiting only reaps the process.
        drop(child.wait());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A program that prints `word` and closes.
    #[cfg(unix)]
    fn says(word: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", &format!("echo {word}")]);
        command
    }

    /// A program that prints `word` and closes.
    #[cfg(windows)]
    fn says(word: &str) -> Command {
        let mut command = Command::new("cmd");
        command.args(["/C", &format!("echo {word}")]);
        command
    }

    /// A program that stays open for a minute.
    #[cfg(unix)]
    fn lingers() -> Command {
        let mut command = Command::new("sleep");
        command.arg("60");
        command
    }

    /// A program that stays open for a minute.
    #[cfg(windows)]
    fn lingers() -> Command {
        let mut command = Command::new("powershell.exe");
        command.args(["-NoProfile", "-Command", "Start-Sleep -Seconds 60"]);
        command
    }

    #[test]
    fn a_dialog_that_closes_in_time_gives_its_code_and_text() {
        let run = run_within(&mut says("allow"), Duration::from_secs(30));
        assert_eq!(run, Some(DialogRun::Closed(Some(0), "allow".to_owned())));
    }

    #[test]
    fn a_dialog_still_open_when_the_time_runs_out_is_killed() {
        let started = Instant::now();
        let run = run_within(&mut lingers(), Duration::from_millis(500));
        assert_eq!(run, Some(DialogRun::TimedOut));
        assert!(started.elapsed() < Duration::from_secs(30));
    }

    #[test]
    fn a_program_that_does_not_exist_cannot_ask() {
        let mut missing = Command::new("rustymem-test-no-such-dialog");
        assert_eq!(run_within(&mut missing, Duration::from_secs(5)), None);
    }
}
