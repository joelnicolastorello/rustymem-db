//! A Windows message box through PowerShell; the texts travel in environment variables, never
//! inside the script, and "No" is the default button. A message box has no timeout, so when the
//! answer time runs out PowerShell is killed, which closes it, and that refuses.

use std::process::Command;
use std::time::Duration;

use rustymem_application::Approval;

use super::deadline::run_within;
use super::{ANSWER_TIME, ApprovalWording, printed_answer};

const SCRIPT: &str = "Add-Type -AssemblyName System.Windows.Forms; \
    $answer = [System.Windows.Forms.MessageBox]::Show($env:RUSTYMEM_QUESTION, $env:RUSTYMEM_TITLE, 'YesNo', 'Warning', 'Button2'); \
    if ($answer -eq 'Yes') { 'allow' } else { 'deny' }";

/// Shows the message box; `None` when PowerShell cannot show it.
pub(super) fn ask(wording: &ApprovalWording, question: &str) -> Option<Approval> {
    message_box(SCRIPT, wording, question, ANSWER_TIME)
}

// Runs a script in PowerShell with the question and the title in its environment.
fn message_box(
    script: &str,
    wording: &ApprovalWording,
    question: &str,
    limit: Duration,
) -> Option<Approval> {
    let mut command = Command::new("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-Command", script])
        .env("RUSTYMEM_QUESTION", question)
        .env("RUSTYMEM_TITLE", wording.title);
    printed_answer(run_within(&mut command, limit)?)
}

#[cfg(test)]
#[cfg(windows)]
mod tests {
    use std::time::Instant;

    use super::*;
    use crate::approval::tests::wording;

    const ENOUGH: Duration = Duration::from_secs(60);

    #[test]
    fn the_printed_word_is_the_answer_and_the_texts_travel_in_the_environment() {
        let check = "if ($env:RUSTYMEM_QUESTION -eq 'q' -and $env:RUSTYMEM_TITLE -eq 't') { 'allow' } else { 'deny' }";
        assert_eq!(
            message_box(check, &wording(), "q", ENOUGH),
            Some(Approval::Granted)
        );
        assert_eq!(
            message_box(check, &wording(), "other", ENOUGH),
            Some(Approval::Denied)
        );
        assert_eq!(message_box("exit 3", &wording(), "q", ENOUGH), None);
    }

    #[test]
    fn a_message_box_left_open_is_closed_and_refused() {
        let started = Instant::now();
        let open = "Start-Sleep -Seconds 120; 'allow'";
        let limit = Duration::from_secs(5);
        assert_eq!(
            message_box(open, &wording(), "q", limit),
            Some(Approval::Denied)
        );
        assert!(started.elapsed() < ENOUGH);
    }
}
