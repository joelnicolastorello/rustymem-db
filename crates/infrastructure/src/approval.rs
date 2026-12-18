//! Asks the person at the computer before a secret is handed out: with a system dialog when one
//! can be shown, otherwise at the terminal. The dialog comes first because a program that owns a
//! pseudo-terminal (`script`, `expect`) can type an answer at a terminal. With no way to ask, the
//! answer is "unavailable", so the gate refuses.

use std::io::{BufRead, IsTerminal, Write};
use std::process::{Command, Stdio};

use rustymem_application::{Approval, Approver};
use rustymem_domain::SecretRequest;

/// Seconds a dialog waits before it counts as a refusal.
const DIALOG_TIMEOUT_SECONDS: u32 = 120;

/// The texts of the question; they come from the presentation layer.
pub struct ApprovalWording {
    /// Dialog title.
    pub title: &'static str,
    /// Label of the button that allows.
    pub allow: &'static str,
    /// Label of the button that refuses; it is the default.
    pub deny: &'static str,
    /// The question for one request.
    pub question: fn(&SecretRequest) -> String,
    /// What follows the question at a terminal, telling what to type to allow.
    pub terminal_hint: &'static str,
    /// The answers that allow at a terminal, in lower case.
    pub terminal_yes: &'static [&'static str],
}

/// Which ways of asking may be used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ApprovalChannels {
    /// A system dialog first, then the terminal.
    DialogOrTerminal,
    /// None: every request is unavailable and therefore refused. Used by tests.
    None,
}

/// Asks with the terminal or a system dialog.
pub struct SystemApprover {
    wording: ApprovalWording,
    channels: ApprovalChannels,
}

impl SystemApprover {
    /// Builds the approver.
    #[must_use]
    pub fn new(wording: ApprovalWording, channels: ApprovalChannels) -> Self {
        Self { wording, channels }
    }

    // Asks at the terminal: only when both standard input and standard error are a terminal, so
    // a pipe cannot answer.
    fn ask_terminal(&self, question: &str) -> Option<Approval> {
        if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
            return None;
        }
        let mut stderr = std::io::stderr().lock();
        write!(stderr, "{question} {}", self.wording.terminal_hint).ok()?;
        stderr.flush().ok()?;
        let mut answer = String::new();
        std::io::stdin().lock().read_line(&mut answer).ok()?;
        let answer = answer.trim().to_lowercase();
        Some(if self.wording.terminal_yes.contains(&answer.as_str()) {
            Approval::Granted
        } else {
            Approval::Denied
        })
    }
}

impl Approver for SystemApprover {
    fn ask(&self, request: &SecretRequest) -> Approval {
        if self.channels == ApprovalChannels::None {
            return Approval::Unavailable;
        }
        let question = (self.wording.question)(request);
        dialog::ask(&self.wording, &question)
            .or_else(|| self.ask_terminal(&question))
            .unwrap_or(Approval::Unavailable)
    }
}

/// Runs a dialog program with no input and returns its exit code and output; `None` when it
/// could not start.
fn run_dialog(command: &mut Command) -> Option<(Option<i32>, String)> {
    let output = command
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_owned();
    Some((output.status.code(), text))
}

#[cfg(target_os = "macos")]
mod dialog {
    //! A Standard Additions dialog through `osascript`; the texts travel as arguments, never
    //! inside the script, and "deny" is the default and the cancel button.

    use std::process::Command;

    use rustymem_application::Approval;

    use super::{ApprovalWording, DIALOG_TIMEOUT_SECONDS, run_dialog};

    const SCRIPT: &str = r#"on run argv
    activate
    try
        set answer to display dialog (item 1 of argv) with title (item 2 of argv) buttons {(item 4 of argv), (item 3 of argv)} default button (item 4 of argv) cancel button (item 4 of argv) giving up after ((item 5 of argv) as integer) with icon caution
    on error number -128
        return "deny"
    end try
    if gave up of answer then return "deny"
    if button returned of answer is (item 3 of argv) then return "allow"
    return "deny"
end run"#;

    /// Shows the dialog; `None` when it cannot be shown.
    pub(super) fn ask(wording: &ApprovalWording, question: &str) -> Option<Approval> {
        let timeout = DIALOG_TIMEOUT_SECONDS.to_string();
        let (code, text) = run_dialog(
            Command::new("/usr/bin/osascript")
                .arg("-e")
                .arg(SCRIPT)
                .args([
                    question,
                    wording.title,
                    wording.allow,
                    wording.deny,
                    &timeout,
                ]),
        )?;
        match (code, text.as_str()) {
            (Some(0), "allow") => Some(Approval::Granted),
            (Some(0), "deny") => Some(Approval::Denied),
            _ => None,
        }
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
mod dialog {
    //! `zenity`, then `kdialog`, when a graphical session is running; markup is off and the
    //! default button refuses.

    use std::process::Command;

    use rustymem_application::Approval;

    use super::{ApprovalWording, DIALOG_TIMEOUT_SECONDS, run_dialog};

    /// Shows the first dialog program found; `None` without a graphical session or program.
    pub(super) fn ask(wording: &ApprovalWording, question: &str) -> Option<Approval> {
        let graphical =
            std::env::var_os("WAYLAND_DISPLAY").is_some() || std::env::var_os("DISPLAY").is_some();
        if !graphical {
            return None;
        }
        zenity(wording, question).or_else(|| kdialog(wording, question))
    }

    // Exit 0 allows, 1 refuses and 5 is the timeout.
    fn zenity(wording: &ApprovalWording, question: &str) -> Option<Approval> {
        let (code, _) = run_dialog(Command::new("zenity").args([
            "--question".to_owned(),
            "--no-markup".to_owned(),
            "--default-cancel".to_owned(),
            format!("--title={}", wording.title),
            format!("--text={question}"),
            format!("--ok-label={}", wording.allow),
            format!("--cancel-label={}", wording.deny),
            format!("--timeout={DIALOG_TIMEOUT_SECONDS}"),
        ]))?;
        match code {
            Some(0) => Some(Approval::Granted),
            Some(1 | 5) => Some(Approval::Denied),
            _ => None,
        }
    }

    // Exit 0 allows and 1 refuses.
    fn kdialog(wording: &ApprovalWording, question: &str) -> Option<Approval> {
        let (code, _) = run_dialog(Command::new("kdialog").args([
            "--title",
            wording.title,
            "--yes-label",
            wording.allow,
            "--no-label",
            wording.deny,
            "--yesno",
            question,
        ]))?;
        match code {
            Some(0) => Some(Approval::Granted),
            Some(1) => Some(Approval::Denied),
            _ => None,
        }
    }
}

#[cfg(windows)]
mod dialog {
    //! A Windows message box through PowerShell; the texts travel in environment variables,
    //! never inside the script, and "No" is the default button.

    use std::process::Command;

    use rustymem_application::Approval;

    use super::{ApprovalWording, run_dialog};

    const SCRIPT: &str = "Add-Type -AssemblyName System.Windows.Forms; \
        $answer = [System.Windows.Forms.MessageBox]::Show($env:RUSTYMEM_QUESTION, $env:RUSTYMEM_TITLE, 'YesNo', 'Warning', 'Button2'); \
        if ($answer -eq 'Yes') { 'allow' } else { 'deny' }";

    /// Shows the message box; `None` when PowerShell cannot show it.
    pub(super) fn ask(wording: &ApprovalWording, question: &str) -> Option<Approval> {
        let (code, text) = run_dialog(
            Command::new("powershell.exe")
                .args(["-NoProfile", "-NonInteractive", "-Command", SCRIPT])
                .env("RUSTYMEM_QUESTION", question)
                .env("RUSTYMEM_TITLE", wording.title),
        )?;
        match (code, text.as_str()) {
            (Some(0), "allow") => Some(Approval::Granted),
            (Some(0), "deny") => Some(Approval::Denied),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{SecretAction, SecretRequest};

    use super::*;

    fn wording() -> ApprovalWording {
        ApprovalWording {
            title: "t",
            allow: "Allow",
            deny: "Deny",
            question: |_| "q".to_owned(),
            terminal_hint: "[yes/no] ",
            terminal_yes: &["yes"],
        }
    }

    #[test]
    fn with_no_channels_every_request_is_unavailable() {
        let approver = SystemApprover::new(wording(), ApprovalChannels::None);
        let request = SecretRequest {
            action: SecretAction::MigrateExport,
            credential: None,
            command: None,
        };
        assert_eq!(approver.ask(&request), Approval::Unavailable);
    }
}
