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

/// The approval question for one request; it names what will be handed out and to what, and
/// for how long the answer will be reused.
#[must_use]
pub fn approval_question(request: &SecretRequest, reuse_minutes: u32) -> String {
    let name = request
        .credential
        .as_ref()
        .map_or("?", CredentialName::as_str);
    let wants = wants(request, name);
    let reuse = reuse_note(request, name, reuse_minutes);
    format!(
        "A command on this computer asked rustymem to {wants}.{reuse} Allow it? If you did not expect this, choose {APPROVAL_DENY}."
    )
}

// What a remembered approval will also cover, when it will be remembered.
fn reuse_note(request: &SecretRequest, name: &str, minutes: u32) -> String {
    if minutes == 0 {
        return String::new();
    }
    format!(
        " Allowing it also lets any {} use of the credential {name}, with any command or path, not only this one, through without asking for the next {minutes} minutes.",
        request.action.as_str()
    )
}

// The warning added when a shown command was cut.
fn cut_note(command: Option<&CommandLine>) -> &'static str {
    if command.is_some_and(CommandLine::is_cut) {
        " (cut: the command is longer than shown; if unsure, deny)"
    } else {
        ""
    }
}

// What the request would do, for the approval question.
fn wants(request: &SecretRequest, name: &str) -> String {
    match request.action {
        SecretAction::Reveal => format!("print the secret of the credential {name}"),
        SecretAction::Exec => {
            let command = request.command.as_ref();
            let shown = command.map_or("?", CommandLine::as_str);
            let cut = cut_note(command);
            format!("give the secret of the credential {name} to this command: {shown}{cut}")
        }
        SecretAction::WidenWindow => match &request.command {
            Some(change) => format!("{}: {}", wants_for_all(request.action), change.as_str()),
            None => wants_for_all(request.action).to_owned(),
        },
        SecretAction::MigrateExport
        | SecretAction::DisableConfirm
        | SecretAction::EnableExec
        | SecretAction::Reseal => wants_for_all(request.action).to_owned(),
        SecretAction::Ssh => {
            let shown = request.command.as_ref().map_or("?", CommandLine::as_str);
            let cut = cut_note(request.command.as_ref());
            format!("log in with the credential {name} and run: {shown}{cut}")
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
            let cut = cut_note(request.command.as_ref());
            format!("send the secret of the credential {name} with this request: {shown}{cut}")
        }
        SecretAction::Repin => {
            let change = request.command.as_ref().map_or("?", CommandLine::as_str);
            let cut = cut_note(request.command.as_ref());
            format!("change the trusted ssh host keys of the credential {name}, {change}{cut}")
        }
        SecretAction::Manage => {
            let change = request.command.as_ref().map_or("?", CommandLine::as_str);
            let cut = cut_note(request.command.as_ref());
            format!(
                "let an assistant change the credential {name}, which has a secret: {change}{cut}"
            )
        }
    }
}

// What a request about every secret or a setting would do, for the approval question.
const fn wants_for_all(action: SecretAction) -> &'static str {
    match action {
        SecretAction::MigrateExport => "seal every stored secret into a migration bundle",
        SecretAction::DisableConfirm => {
            "stop asking before secrets are handed out (reveal-confirm off)"
        }
        SecretAction::EnableExec => "let `cred exec` give secrets to programs again (exec on)",
        SecretAction::WidenWindow => {
            "let one approval cover more minutes of later uses (a longer approval-window)"
        }
        _ => {
            "seal the current security settings and credentials as yours; allow it only right after you ran `rustymem cred seal`"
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
            "secret not printed: `cred show --reveal` prints only to a terminal, for a person; assistants and scripts use `rustymem ssh`, `rustymem http` or `rustymem cred exec NAME --env VAR -- PROGRAM`; `cred exec` gives the whole secret to that program and only masks it where it appears as is in its output (not when shorter than four bytes, nor encoded or transformed)"
        }
        Refusal::Program => {
            "secret not handed out: `cred exec` never gives a secret to a shell, an interpreter, a wrapper or a program that prints its environment; name the program that uses it (for example `sshpass -e ssh`, `psql` or `curl`)"
        }
        Refusal::Unbound => {
            "secret not handed out: through `rustymem agent` (a sandboxed assistant), `rustymem ssh` and `rustymem http` use only credentials bound to their host; the owner binds one with `rustymem cred bind NAME on`"
        }
        Refusal::ExecOff => {
            "secret not handed out: `cred exec` is off (strict mode, or the seal is broken); use `rustymem ssh` or `rustymem http`, or the owner runs `rustymem config set exec on`"
        }
        Refusal::Tampered => {
            "secret not handed out: the security settings changed outside rustymem (the seal is broken); check `rustymem doctor`, and the owner runs `rustymem cred seal` if the change was theirs"
        }
        Refusal::Bound => {
            "secret not handed out: the credential is bound to its host, so only `rustymem ssh NAME -- COMMAND` and `rustymem http NAME PATH` use it and its host, port, user and kind stay as stored; `rustymem cred bind NAME off` frees it after the owner approves"
        }
    }
}

/// The reason in the macOS owner prompt, which reads "rustymem is trying to ..." and asks for
/// Touch ID or the login password; a cut command and a reused approval are said too.
#[must_use]
pub fn owner_reason(request: &SecretRequest, reuse_minutes: u32) -> String {
    let name = request
        .credential
        .as_ref()
        .map_or("?", CredentialName::as_str);
    let mut reason = owner_action(request, name);
    reason.push_str(cut_note(request.command.as_ref()));
    if reuse_minutes > 0 {
        reason.push_str(", and allow any ");
        reason.push_str(request.action.as_str());
        reason.push_str(" use of ");
        reason.push_str(name);
        reason.push_str(", with any command, for ");
        reason.push_str(&reuse_minutes.to_string());
        reason.push_str(" minutes without asking");
    }
    reason
}

// What the request would do, in the words of the macOS owner prompt.
fn owner_action(request: &SecretRequest, name: &str) -> String {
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
        SecretAction::Repin => {
            let change = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("change the trusted host keys of the credential {name}, {change}")
        }
        SecretAction::EnableExec => "let programs receive passwords again".to_owned(),
        SecretAction::WidenWindow => {
            let change = request.command.as_ref().map_or("", CommandLine::as_str);
            format!("remember approvals for longer, {change}")
        }
        SecretAction::Reseal => "seal the security settings as yours".to_owned(),
        SecretAction::Manage => {
            let change = request.command.as_ref().map_or("?", CommandLine::as_str);
            format!("let an assistant change the credential {name}: {change}")
        }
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

/// What a complete `cred handover` did; `released` says the seal went to no build.
pub(crate) fn handed_over(outcome: &HandedOver) -> String {
    let moved = format!("secrets handed over: {}\n", outcome.moved.len());
    if outcome.released {
        format!(
            "{moved}the seal now belongs to no build: run `rustymem cred seal` with the new one\n"
        )
    } else {
        moved
    }
}

/// A handover that left secrets with this build; the names are what the install scripts read.
/// Then one `pending NAME` line per secret left, for scripts (`rekey-keychain-macos.sh`).
pub(crate) fn handover_incomplete(moved: usize, left: &[String]) -> String {
    let mut text = format!(
        "secrets handed over: {moved}; left where they were: {}; run the same `cred handover` again once the cause is fixed (what already moved is skipped, and the seal stays with this build)",
        left.join(", ")
    );
    for name in left {
        text.push_str("\npending ");
        text.push_str(name);
    }
    text
}

/// Stored secrets the keychain did not give back.
pub(crate) fn secrets_missing(names: &[String]) -> String {
    format!(
        "marked as stored but missing from the system keychain: {}; nothing was written (store each again with `cred add NAME --secret-stdin`, or remove it)",
        names.join(", ")
    )
}

/// Another command changed the same data meanwhile.
pub(crate) const CONFLICT: &str =
    "another rustymem command changed the same data meanwhile; nothing was changed, run this again";

/// What `cred bind` did.
pub(crate) fn binding_changed(credential: &Credential) -> String {
    let name = credential.name.as_str();
    match credential.binding {
        Binding::Bound => format!(
            "credential bound: {name}; only `rustymem ssh {name} -- COMMAND` and `rustymem http {name} PATH` use its secret now, against its stored host\n"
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
/// A release build was given the folder keychain of the tests; it refuses rather than use the
/// real keychain in its place.
pub const TEST_VAULT_UNSUPPORTED: &str = "RUSTYMEM_TEST_VAULT is set, but only development builds can use a test keychain; unset it to use the system keychain";
/// A test keychain together with an agent socket: the agent would use its own database and
/// keychain, so nothing runs.
pub const TEST_VAULT_WITH_AGENT: &str = "RUSTYMEM_TEST_VAULT and RUSTYMEM_AGENT are both set; the agent would use its own database and keychain, so nothing was run";

#[cfg(test)]
mod tests {
    use super::*;

    fn exec(command: CommandLine) -> SecretRequest {
        SecretRequest {
            action: SecretAction::Exec,
            credential: Some(CredentialName::new("box").unwrap()),
            command: Some(command),
        }
    }

    #[test]
    fn a_reused_approval_says_for_how_long_and_for_what() {
        let request = exec(CommandLine::from_parts(["psql", "-h", "db"]));
        let question = approval_question(&request, 30);
        assert!(question.contains("next 30 minutes"), "{question}");
        assert!(question.contains("box"), "{question}");
        assert!(!approval_question(&request, 0).contains("minutes"));
        assert!(owner_reason(&request, 30).contains("30 minutes"));
    }

    #[test]
    fn every_channel_says_the_whole_scope_of_a_question() {
        let request = exec(CommandLine::from_parts(["psql", "-h", "db"]));
        let question = approval_question(&request, 30);
        assert!(question.contains("with any command or path, not only this one"));
        assert!(owner_reason(&request, 30).contains("allow any exec use of box, with any command"));
        let repin = SecretRequest {
            action: SecretAction::Repin,
            credential: Some(CredentialName::new("box").unwrap()),
            command: Some(CommandLine::from_text(
                "10.0.0.5:22 from a scan: none to SHA256:x",
            )),
        };
        for text in [approval_question(&repin, 0), owner_reason(&repin, 0)] {
            assert!(text.contains("none to SHA256:x"), "{text}");
        }
        let window = SecretRequest {
            action: SecretAction::WidenWindow,
            credential: None,
            command: Some(CommandLine::from_text("0 to 30 minutes")),
        };
        for text in [approval_question(&window, 0), owner_reason(&window, 0)] {
            assert!(text.contains("0 to 30 minutes"), "{text}");
        }
        let bind = SecretRequest {
            action: SecretAction::Manage,
            credential: Some(CredentialName::new("box").unwrap()),
            command: Some(CommandLine::from_text("bind to ssh host h port 22 user u")),
        };
        for text in [approval_question(&bind, 0), owner_reason(&bind, 0)] {
            assert!(
                text.contains("bind to ssh host h") && !text.contains(": ?"),
                "{text}"
            );
        }
    }

    #[test]
    fn a_cut_command_is_announced_in_the_owner_prompt_too() {
        let long = "a".repeat(300);
        let request = exec(CommandLine::from_parts(["sh", "-c", &long]));
        assert!(owner_reason(&request, 0).contains("cut"));
        assert!(approval_question(&request, 0).contains("cut"));
    }
}
