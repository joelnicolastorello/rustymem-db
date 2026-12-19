//! Texts about handing out secrets: the approval question, refusals and the secret log.

use rustymem_application::{HandedOver, Refusal};
use rustymem_domain::{
    Binding, CommandLine, Credential, CredentialName, SecretAction, SecretRequest, SecretUse,
};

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
    let wants = wants(request, name);
    format!(
        "A command on this computer asked rustymem to {wants}. Allow it? If you did not expect this, choose {APPROVAL_DENY}."
    )
}

// What the request would do, for the approval question.
fn wants(request: &SecretRequest, name: &str) -> String {
    match request.action {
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
        SecretAction::Ssh => {
            let shown = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("log in with the credential {name} and run: {shown}")
        }
        SecretAction::Unbind => {
            format!("unbind the credential {name}, so any program `cred exec` starts may get it")
        }
        SecretAction::Handover => {
            let shown = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!(
                "give every stored secret to the program {shown}, which keeps them as its own; allow it only right after you installed a new rustymem there"
            )
        }
        SecretAction::Http => {
            let shown = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("send the secret of the credential {name} with this request: {shown}")
        }
        SecretAction::Repin => {
            format!("replace or clear the pinned ssh host keys of the credential {name}")
        }
        SecretAction::EnableExec => {
            "let `cred exec` give secrets to programs again (exec on)".to_owned()
        }
        SecretAction::WidenWindow => {
            "let one approval cover more minutes of later uses (a longer approval-window)"
                .to_owned()
        }
        SecretAction::Reseal => {
            "seal the current security settings and credentials as yours; allow it only right after you ran `rustymem cred seal`".to_owned()
        }
    }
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
        Refusal::Unbound => {
            "secret not handed out: through `rustymem agent` (a sandboxed assistant), `rustymem ssh` uses only credentials bound to their host; the owner binds one with `rustymem cred bind NAME on`"
        }
        Refusal::ExecOff => {
            "secret not handed out: `cred exec` is off (strict mode, or the seal is broken); use `rustymem ssh` or `rustymem http`, or the owner runs `rustymem config set exec on`"
        }
        Refusal::Tampered => {
            "secret not handed out: the security settings changed outside rustymem (the seal is broken); check `rustymem doctor`, and the owner runs `rustymem cred seal` if the change was theirs"
        }
        Refusal::Bound => {
            "secret not handed out: the credential is bound to its host, so only `rustymem ssh NAME -- COMMAND` uses it and its host, port, user and kind stay as stored; `rustymem cred bind NAME off` frees it after the owner approves"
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
        SecretAction::Ssh => {
            let command = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("log in with the password of the credential {name} and run: {command}")
        }
        SecretAction::Unbind => {
            format!("let any program use the password of the credential {name}")
        }
        SecretAction::Handover => {
            let binary = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("give every password to the new rustymem at {binary}")
        }
        SecretAction::Http => {
            let command = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("send the password of the credential {name} with: {command}")
        }
        SecretAction::Repin => format!("change the trusted host keys of the credential {name}"),
        SecretAction::EnableExec => "let programs receive passwords again".to_owned(),
        SecretAction::WidenWindow => "remember approvals for longer".to_owned(),
        SecretAction::Reseal => "seal the security settings as yours".to_owned(),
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
        (
            SecretAction::DisableConfirm
            | SecretAction::EnableExec
            | SecretAction::WidenWindow
            | SecretAction::Reseal,
            _,
        ) => String::new(),
        (SecretAction::Exec | SecretAction::Ssh | SecretAction::Http, Some(command)) => {
            format!(" {credential} for: {}", command.as_str())
        }
        (SecretAction::Handover, Some(command)) => {
            format!(" {credential} to: {}", command.as_str())
        }
        _ => format!(" {credential}"),
    };
    format!(
        "{} UTC: {}{target}, {}\n",
        entry.at.civil_minute(),
        request.action.as_str(),
        entry.outcome.as_str()
    )
}

/// What `cred handover` did; `released` says the seal was given up for the new build.
pub(crate) fn handed_over(outcome: &HandedOver, released: bool) -> String {
    let names = |list: &[CredentialName]| {
        list.iter()
            .map(CredentialName::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    };
    let moved = format!("secrets handed over: {}\n", outcome.moved.len());
    if outcome.failed.is_empty() && !released {
        return moved;
    }
    if outcome.failed.is_empty() {
        return format!(
            "{moved}the seal now belongs to no build: run `rustymem cred seal` with the new one\n"
        );
    }
    format!(
        "{moved}not taken by the new build, still with this one: {}; run `cred handover --to BINARY NAME...` again for them\n",
        names(&outcome.failed)
    )
}

/// What `cred bind` did.
pub(crate) fn binding_changed(credential: &Credential) -> String {
    let name = credential.name.as_str();
    match credential.binding {
        Binding::Bound => format!(
            "credential bound: {name}; only `rustymem ssh {name} -- COMMAND` uses its secret now, against its stored host\n"
        ),
        Binding::Open => format!("credential unbound: {name}; `cred exec` may use it again\n"),
    }
}

/// What the agent answers to a command it never runs for a sandboxed assistant.
pub const AGENT_REFUSED: &str = "rustymem: not run: through `rustymem agent` a sandboxed assistant gets memory commands, credential metadata, `cred bind`, `cred pin`, and `rustymem ssh` and `rustymem http` with bound credentials; never `cred exec`, `cred rm`, `cred handover`, `cred seal`, `migrate`, `export`, `import`, `backup`, `config set` or `--db`\n";
/// Arguments the agent cannot carry.
pub const AGENT_NOT_UTF8: &str = "arguments must be UTF-8 to reach rustymem agent";
/// `rustymem agent` on Windows.
pub const AGENT_UNIX_ONLY: &str = "rustymem agent runs on macOS and Linux";
