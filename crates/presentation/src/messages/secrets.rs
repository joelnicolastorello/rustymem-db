//! Texts about handing out secrets: the approval question, refusals and the secret log.

use rustymem_application::Refusal;
use rustymem_domain::{CommandLine, CredentialName, SecretAction, SecretRequest, SecretUse};

/// Title of the approval dialog.
pub const APPROVAL_TITLE: &str = "rustymem: secret requested";
/// Button that hands the secret out.
pub const APPROVAL_ALLOW: &str = "Allow";
/// Button that refuses; it is the default.
pub const APPROVAL_DENY: &str = "Deny";
/// What follows the question at a terminal.
pub const APPROVAL_TERMINAL_HINT: &str = "Type yes to allow; anything else refuses: ";
/// Answers that allow at a terminal.
pub const APPROVAL_YES: &[&str] = &["yes", "y"];

/// The approval question for one request; it names what will be handed out and to what.
#[must_use]
pub fn approval_question(request: &SecretRequest) -> String {
    let name = request
        .credential
        .as_ref()
        .map_or("?", CredentialName::as_str);
    let wants = match request.action {
        SecretAction::Reveal => format!("print the secret of the credential {name}"),
        SecretAction::Exec => {
            let command = request.command.as_ref();
            let shown = command.map_or("?", CommandLine::as_str);
            let cut = if command.is_some_and(CommandLine::is_cut) {
                " (cut: the command is longer; if unsure, deny)"
            } else {
                ""
            };
            format!("give the secret of the credential {name} to this command: {shown}{cut}")
        }
        SecretAction::MigrateExport => {
            "seal every stored secret into a migration bundle".to_owned()
        }
        SecretAction::DisableConfirm => {
            "stop asking before secrets are handed out (reveal-confirm off)".to_owned()
        }
    };
    format!(
        "A command on this computer asked rustymem to {wants}. Allow it? If you did not expect this, choose {APPROVAL_DENY}."
    )
}

/// Text for a secret that was not handed out.
pub(crate) const fn not_approved(refusal: Refusal) -> &'static str {
    match refusal {
        Refusal::Denied => {
            "secret not handed out: the owner refused or did not answer in two minutes; it is in `rustymem cred log`"
        }
        Refusal::NoPrompt => {
            "secret not handed out: there is no way to ask the owner here (no Touch ID or password prompt, dialog or terminal); run the command at the computer itself"
        }
        Refusal::NotTerminal => {
            "secret not printed: `cred show --reveal` prints only to a terminal, for a person; assistants and scripts use `rustymem cred exec NAME --env VAR -- PROGRAM`, which never shows the secret"
        }
        Refusal::Program => {
            "secret not handed out: `cred exec` never gives a secret to a shell, an interpreter, a wrapper or a program that prints its environment; name the program that uses it (for example `sshpass -e ssh`, `psql` or `curl`)"
        }
    }
}

/// The reason in the macOS owner prompt, which reads "rustymem is trying to ..." and asks for
/// Touch ID or the login password.
#[must_use]
pub fn owner_reason(request: &SecretRequest) -> String {
    let name = request
        .credential
        .as_ref()
        .map_or("?", CredentialName::as_str);
    match request.action {
        SecretAction::Reveal => format!("show the password of the credential {name} on screen"),
        SecretAction::Exec => {
            let command = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("give the password of the credential {name} to: {command}")
        }
        SecretAction::MigrateExport => {
            "seal every stored password into a migration bundle".to_owned()
        }
        SecretAction::DisableConfirm => "stop asking before passwords are used".to_owned(),
    }
}

/// One line of `cred log`: when, what, for which credential and command, and how it ended.
pub(crate) fn secret_use_line(entry: &SecretUse) -> String {
    let request = &entry.request;
    let credential = request
        .credential
        .as_ref()
        .map_or("all secrets", CredentialName::as_str);
    let target = match (request.action, &request.command) {
        (SecretAction::DisableConfirm, _) => String::new(),
        (SecretAction::Exec, Some(command)) => format!(" {credential} for: {}", command.as_str()),
        _ => format!(" {credential}"),
    };
    format!(
        "{} UTC: {}{target}, {}\n",
        entry.at.civil_minute(),
        request.action.as_str(),
        entry.outcome.as_str()
    )
}
