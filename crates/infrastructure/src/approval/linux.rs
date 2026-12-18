//! `zenity`, then `kdialog`, when a graphical session is running; markup is off and the default
//! button refuses. zenity closes by itself when the answer time runs out; kdialog has no timeout,
//! so it is killed then. Either way that is a refusal.

use std::process::Command;
use std::time::Duration;

use rustymem_application::Approval;

use super::deadline::{DialogRun, run_within};
use super::{ANSWER_TIME, ApprovalWording};

/// Shows the first dialog program found; `None` without a graphical session or program.
pub(super) fn ask(wording: &ApprovalWording, question: &str) -> Option<Approval> {
    let graphical =
        std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
    if !graphical {
        return None;
    }
    zenity(Command::new("zenity"), wording, question, ANSWER_TIME)
        .or_else(|| kdialog(Command::new("kdialog"), wording, question, ANSWER_TIME))
}

// Exit 0 allows, 1 refuses and 5 is zenity's own timeout.
fn zenity(
    mut program: Command,
    wording: &ApprovalWording,
    question: &str,
    limit: Duration,
) -> Option<Approval> {
    program.args([
        "--question".to_owned(),
        "--no-markup".to_owned(),
        "--default-cancel".to_owned(),
        format!("--title={}", wording.title),
        format!("--text={question}"),
        format!("--ok-label={}", wording.allow),
        format!("--cancel-label={}", wording.deny),
        format!("--timeout={}", limit.as_secs()),
    ]);
    match run_within(&mut program, limit)? {
        DialogRun::Closed(Some(0), _) => Some(Approval::Granted),
        DialogRun::Closed(Some(1 | 5), _) | DialogRun::TimedOut => Some(Approval::Denied),
        DialogRun::Closed(..) => None,
    }
}

// Exit 0 allows and 1 refuses; a kdialog still open when the time runs out is killed.
fn kdialog(
    mut program: Command,
    wording: &ApprovalWording,
    question: &str,
    limit: Duration,
) -> Option<Approval> {
    program.args([
        "--title",
        wording.title,
        "--yes-label",
        wording.allow,
        "--no-label",
        wording.deny,
        "--yesno",
        question,
    ]);
    match run_within(&mut program, limit)? {
        DialogRun::Closed(Some(0), _) => Some(Approval::Granted),
        DialogRun::Closed(Some(1), _) | DialogRun::TimedOut => Some(Approval::Denied),
        DialogRun::Closed(..) => None,
    }
}

#[cfg(test)]
#[cfg(unix)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::approval::tests::wording;

    const ENOUGH: Duration = Duration::from_secs(30);

    /// A shell standing in for a dialog program: it runs `script` and ignores the dialog's
    /// arguments, which become its positional parameters.
    fn stand_in(script: &str) -> Command {
        let mut command = Command::new("sh");
        command.args(["-c", script, "dialog"]);
        command
    }

    #[test]
    fn kdialog_answers_by_exit_code() {
        let ask = |script| kdialog(stand_in(script), &wording(), "q", ENOUGH);
        assert_eq!(ask("exit 0"), Some(Approval::Granted));
        assert_eq!(ask("exit 1"), Some(Approval::Denied));
        assert_eq!(ask("exit 9"), None);
    }

    #[test]
    fn a_kdialog_left_open_is_killed_and_refused() {
        let started = Instant::now();
        let limit = Duration::from_millis(500);
        let answer = kdialog(stand_in("exec sleep 60"), &wording(), "q", limit);
        assert_eq!(answer, Some(Approval::Denied));
        assert!(started.elapsed() < ENOUGH);
    }

    #[test]
    fn zenity_answers_by_exit_code_and_its_timeout_refuses() {
        let ask = |script| zenity(stand_in(script), &wording(), "q", ENOUGH);
        assert_eq!(ask("exit 0"), Some(Approval::Granted));
        assert_eq!(ask("exit 1"), Some(Approval::Denied));
        assert_eq!(ask("exit 5"), Some(Approval::Denied));
        assert_eq!(ask("exit 9"), None);
        let started = Instant::now();
        let limit = Duration::from_millis(500);
        let answer = zenity(stand_in("exec sleep 60"), &wording(), "q", limit);
        assert_eq!(answer, Some(Approval::Denied));
        assert!(started.elapsed() < ENOUGH);
    }

    #[test]
    fn the_texts_travel_as_arguments() {
        let check = r#"[ "$1" = --title ] && [ "$2" = t ] && [ "$8" = 'q; echo $HOME' ]"#;
        let answer = kdialog(stand_in(check), &wording(), "q; echo $HOME", ENOUGH);
        assert_eq!(answer, Some(Approval::Granted));
    }
}
