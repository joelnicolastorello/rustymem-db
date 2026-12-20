//! Asks the person at the computer before a secret is handed out. On macOS only the owner can
//! answer: Touch ID or the login password, drawn by the system, so no program can click or type
//! the answer. Elsewhere it asks with a system dialog when one can be shown, otherwise at the
//! terminal. The dialog comes first because a program that owns a
//! pseudo-terminal (`script`, `expect`) can type an answer at a terminal. With no way to ask, the
//! answer is "unavailable", so the gate refuses. Two minutes without an answer refuse; a dialog
//! still open then is closed by ending its process.

// The Linux and Windows dialog adapters are built on every system, so the compiler and clippy
// check both on any machine; each system asks with its own, and tests that need its real program
// run only there. The macOS owner prompt needs its framework, so it is built only on macOS.
mod deadline;
#[cfg_attr(
    not(all(unix, not(target_os = "macos"))),
    allow(dead_code, reason = "built everywhere to be checked; used on Linux")
)]
mod linux;
#[cfg(target_os = "macos")]
mod owner;
#[cfg_attr(
    not(windows),
    allow(dead_code, reason = "built everywhere to be checked; used on Windows")
)]
mod windows;

use std::io::{IsTerminal, Write};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::Duration;

use rustymem_application::{Approval, Approver};
use rustymem_domain::SecretRequest;

#[cfg(all(unix, not(target_os = "macos")))]
use linux as dialog;
#[cfg(windows)]
use windows as dialog;

/// How long a question waits for an answer before it counts as a refusal.
const ANSWER_TIME: Duration = Duration::from_secs(120);

/// The texts of the question; they come from the presentation layer.
pub struct ApprovalWording {
    /// Dialog title.
    pub title: &'static str,
    /// Label of the button that allows.
    pub allow: &'static str,
    /// Label of the button that refuses; it is the default.
    pub deny: &'static str,
    /// The question for one request and the minutes its approval would be reused.
    pub question: fn(&SecretRequest, u32) -> String,
    /// What follows the question at a terminal, telling what to type to allow.
    pub terminal_hint: &'static str,
    /// The answers that allow at a terminal, in lower case.
    pub terminal_yes: &'static [&'static str],
    /// The reason in the macOS owner prompt, which reads "rustymem is trying to ...", with the
    /// minutes its approval would be reused.
    pub owner_reason: fn(&SecretRequest, u32) -> String,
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

    // On macOS only the owner prompt asks; a terminal could be answered by a program that owns
    // a pseudo-terminal, so it is never a fallback there.
    #[cfg(target_os = "macos")]
    fn ask_system(&self, request: &SecretRequest, reuse: u32) -> Option<Approval> {
        owner::ask(&(self.wording.owner_reason)(request, reuse), ANSWER_TIME)
    }

    // Elsewhere a system dialog first, then the terminal.
    #[cfg(not(target_os = "macos"))]
    fn ask_system(&self, request: &SecretRequest, reuse: u32) -> Option<Approval> {
        let question = (self.wording.question)(request, reuse);
        dialog::ask(&self.wording, &question).or_else(|| self.ask_terminal(&question))
    }

    // Asks at the terminal: only when both standard input and standard error are a terminal, so
    // a pipe cannot answer. No answer within the time refuses.
    #[cfg_attr(
        target_os = "macos",
        allow(dead_code, reason = "never a fallback on macOS")
    )]
    fn ask_terminal(&self, question: &str) -> Option<Approval> {
        if !(std::io::stdin().is_terminal() && std::io::stderr().is_terminal()) {
            return None;
        }
        let mut stderr = std::io::stderr().lock();
        write!(stderr, "{question} {}", self.wording.terminal_hint).ok()?;
        stderr.flush().ok()?;
        match line_within(read_input_line, ANSWER_TIME) {
            Typed::Line(answer) => {
                let answer = answer.trim().to_lowercase();
                Some(if self.wording.terminal_yes.contains(&answer.as_str()) {
                    Approval::Granted
                } else {
                    Approval::Denied
                })
            }
            Typed::Late => {
                // Ends the question's line, so the refusal that follows starts on its own.
                drop(writeln!(stderr));
                Some(Approval::Denied)
            }
            Typed::Failed => None,
        }
    }
}

impl Approver for SystemApprover {
    fn ask(&self, request: &SecretRequest, reuse_minutes: u32) -> Approval {
        if self.channels == ApprovalChannels::None {
            return Approval::Unavailable;
        }
        self.ask_system(request, reuse_minutes)
            .unwrap_or(Approval::Unavailable)
    }
}

/// What came back from the terminal.
#[derive(Debug, PartialEq, Eq)]
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "never a fallback on macOS")
)]
enum Typed {
    /// A line arrived in time.
    Line(String),
    /// Nothing arrived in time.
    Late,
    /// Standard input could not be read.
    Failed,
}

/// One line of standard input; its end gives an empty line, a failure `None`.
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "never a fallback on macOS")
)]
fn read_input_line() -> Option<String> {
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).ok().map(|_| line)
}

/// Runs `read` on a thread of its own and waits at most `limit` for its line. A reader still
/// blocked then stays so until the process ends, which follows the refusal at once.
#[cfg_attr(
    target_os = "macos",
    allow(dead_code, reason = "never a fallback on macOS")
)]
fn line_within(read: fn() -> Option<String>, limit: Duration) -> Typed {
    let (sender, receiver) = mpsc::channel();
    let started = std::thread::Builder::new().spawn(move || {
        // After a timeout nobody waits for the line, so a failed send is expected.
        drop(sender.send(read()));
    });
    if started.is_err() {
        return Typed::Failed;
    }
    match receiver.recv_timeout(limit) {
        Ok(Some(line)) => Typed::Line(line),
        Ok(None) | Err(RecvTimeoutError::Disconnected) => Typed::Failed,
        Err(RecvTimeoutError::Timeout) => Typed::Late,
    }
}

/// The answer of a dialog script that prints `allow` or `deny`: anything else means it could not
/// ask, and a dialog killed when time ran out refuses.
fn printed_answer(run: deadline::DialogRun) -> Option<Approval> {
    match run {
        deadline::DialogRun::TimedOut => Some(Approval::Denied),
        deadline::DialogRun::Closed(Some(0), text) if text == "allow" => Some(Approval::Granted),
        deadline::DialogRun::Closed(Some(0), text) if text == "deny" => Some(Approval::Denied),
        deadline::DialogRun::Closed(..) => None,
    }
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use rustymem_domain::{SecretAction, SecretRequest};

    use super::*;

    /// Texts for the dialog tests of every system.
    pub(super) fn wording() -> ApprovalWording {
        ApprovalWording {
            title: "t",
            allow: "Allow",
            deny: "Deny",
            question: |_, _| "q".to_owned(),
            terminal_hint: "[yes/no] ",
            terminal_yes: &["yes"],
            owner_reason: |_, _| "r".to_owned(),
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
        assert_eq!(approver.ask(&request, 0), Approval::Unavailable);
    }

    #[test]
    fn a_line_typed_in_time_is_the_answer_and_a_failed_read_cannot_ask() {
        let typed = line_within(|| Some("yes\n".to_owned()), Duration::from_secs(20));
        assert_eq!(typed, Typed::Line("yes\n".to_owned()));
        assert_eq!(line_within(|| None, Duration::from_secs(20)), Typed::Failed);
    }

    #[test]
    fn no_line_within_the_time_is_late() {
        let started = Instant::now();
        let slow = || {
            std::thread::sleep(Duration::from_secs(30));
            Some("yes\n".to_owned())
        };
        assert_eq!(line_within(slow, Duration::from_millis(200)), Typed::Late);
        assert!(started.elapsed() < Duration::from_secs(20));
    }

    #[test]
    fn only_the_printed_words_answer_and_a_timeout_refuses() {
        use super::deadline::DialogRun;

        let closed = |code, text: &str| DialogRun::Closed(code, text.to_owned());
        assert_eq!(
            printed_answer(closed(Some(0), "allow")),
            Some(Approval::Granted)
        );
        assert_eq!(
            printed_answer(closed(Some(0), "deny")),
            Some(Approval::Denied)
        );
        assert_eq!(printed_answer(DialogRun::TimedOut), Some(Approval::Denied));
        assert_eq!(printed_answer(closed(Some(1), "allow")), None);
        assert_eq!(printed_answer(closed(None, "")), None);
    }
}
