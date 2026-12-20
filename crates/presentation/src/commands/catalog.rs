//! Index, topic, credential and settings commands.

use std::ffi::OsString;
use std::path::Path;

use std::io::IsTerminal;

use rustymem_application::{
    AppError, BindCredential, ChangeSetting, CredentialQueries, DescribeTopic, ExecInput,
    ExecWithSecret, HandOverSecrets, HandoverPorts, IndexQueries, ReceiveSecret, RemoveCredential,
    RevealSecret, SaveCredential, SaveCredentialInput, Screen, SecretLogQuery, SettingsQuery,
    SshInput, SshWithSecret, TopicQueries, handover_receipt,
};
use rustymem_domain::{Binding, CredentialName, Field, SECRET_MAX_BYTES, SettingKey};

use super::{Services, secret_input};
use crate::cli::{ConfigAction, CredAction, CredArgs, TopicAction};
use crate::views::{self, ContentsView, CredentialView, IndexView, SecretUseView, TopicView};
use crate::{messages, render};

/// `index`: what the session start loads.
pub(super) fn index(
    services: &Services<'_>,
    here: Option<&Path>,
    json: bool,
) -> Result<String, AppError> {
    let index = IndexQueries::new(
        services.memories,
        services.topics,
        services.credentials,
        services.settings,
    )
    .session_index(here)?;
    if json {
        views::json(&IndexView::from(&index))
    } else {
        Ok(render::index(&index))
    }
}

/// `topics`: list, show or describe.
pub(super) fn topics(
    services: &Services<'_>,
    action: Option<&TopicAction>,
    json: bool,
) -> Result<String, AppError> {
    let queries = TopicQueries::new(services.topics, services.memories, services.credentials);
    match action {
        None => {
            let topics = queries.list()?;
            if json {
                views::json(&topics.iter().map(TopicView::from).collect::<Vec<_>>())
            } else {
                Ok(render::topics(&topics))
            }
        }
        Some(TopicAction::Show { name }) => {
            let contents = queries.contents(name)?;
            if json {
                views::json(&ContentsView::from(&contents))
            } else {
                Ok(render::topic_contents(&contents))
            }
        }
        Some(TopicAction::Set { name, description }) => {
            DescribeTopic::new(services.topics, services.clock).execute(name, description)?;
            Ok(messages::saved(messages::Done::TopicSaved, name))
        }
    }
}

/// `cred show --reveal`: the secret, printed only to a terminal after the gate.
fn reveal(services: &Services<'_>, name: &str) -> Result<String, AppError> {
    let gate = services.gate();
    let screen = if std::io::stdout().is_terminal() && std::io::stdin().is_terminal() {
        Screen::Terminal
    } else {
        Screen::Captured
    };
    let secret =
        RevealSecret::new(services.credentials, services.secrets, &gate).execute(name, screen)?;
    Ok(format!("{}\n", secret.expose()))
}

/// `cred`: credential metadata and keychain secrets; `via_agent` marks a sandboxed assistant's
/// command, whose changes of where a secret goes need the owner.
pub(super) fn credentials(
    services: &Services<'_>,
    action: &CredAction,
    json: bool,
    via_agent: bool,
) -> Result<String, AppError> {
    let queries = CredentialQueries::new(services.credentials);
    match action {
        CredAction::Add(args) => save_credential(services, args, via_agent),
        CredAction::Show { name, reveal: true } => reveal(services, name),
        CredAction::Show {
            name,
            reveal: false,
        } => {
            let credential = queries.show(name)?;
            if json {
                views::json(&CredentialView::from(&credential))
            } else {
                Ok(render::credential(&credential))
            }
        }
        CredAction::List { topic } => {
            let list = queries.list(topic.as_deref())?;
            if json {
                views::json(&list.iter().map(CredentialView::from).collect::<Vec<_>>())
            } else {
                Ok(render::credentials(&list))
            }
        }
        CredAction::Exec { .. } => Ok(String::new()),
        CredAction::Log { verify: true, .. } => super::guarded::verify_log(services),
        CredAction::Pin {
            name,
            keys_stdin,
            clear,
        } => super::guarded::pin(services, name, *keys_stdin, *clear),
        CredAction::Seal => super::guarded::seal(services),
        CredAction::Log { limit, .. } => log(services, *limit, json),
        CredAction::Bind { name, state } => bind(services, name, state, via_agent),
        CredAction::Handover { to, names } => handover(services, to, names),
        CredAction::Receive { name } => receive(services, name),
        CredAction::Rm { name } => {
            RemoveCredential::new(services.credentials, services.secrets, services.work)
                .execute(name)?;
            Ok(messages::saved(messages::Done::CredentialRemoved, name))
        }
    }
}

/// `cred receive`: standard input, byte for byte, into the keychain, then the receipt line.
fn receive(services: &Services<'_>, name: &str) -> Result<String, AppError> {
    let limit = u64::try_from(SECRET_MAX_BYTES).unwrap_or(u64::MAX);
    let bytes = super::read_limited(std::io::stdin().lock(), limit, Field::Secret)?;
    let secret = String::from_utf8(bytes).map_err(|_| AppError::Files {
        detail: "standard input is not UTF-8".to_owned(),
    })?;
    let kept = ReceiveSecret::new(services.secrets).execute(name, &secret)?;
    Ok(handover_receipt(&CredentialName::new(name)?, kept))
}

/// `cred log`: the newest requests for secrets.
fn log(services: &Services<'_>, limit: u32, json: bool) -> Result<String, AppError> {
    let entries = SecretLogQuery::new(services.secret_log).recent(limit)?;
    if json {
        views::json(&entries.iter().map(SecretUseView::from).collect::<Vec<_>>())
    } else {
        Ok(render::secret_log(&entries))
    }
}

/// `cred exec`: runs a program with the secret in a variable or on its standard input; returns
/// the program's exit code.
pub(super) fn exec(
    services: &Services<'_>,
    name: &str,
    variable: &str,
    stdin: bool,
    command: &[OsString],
) -> Result<u8, AppError> {
    let input = ExecInput {
        name: name.to_owned(),
        variable: variable.to_owned(),
        stdin,
        command: command.to_vec(),
    };
    let gate = services.gate();
    ExecWithSecret::new(
        services.credentials,
        services.secrets,
        services.programs,
        &gate,
    )
    .execute(&input)
}

/// `cred bind NAME on|off`: binding is free for the owner, unbinding asks the owner.
fn bind(
    services: &Services<'_>,
    name: &str,
    state: &str,
    via_agent: bool,
) -> Result<String, AppError> {
    let binding = if state == "on" {
        Binding::Bound
    } else {
        Binding::Open
    };
    let gate = services.gate();
    let credential =
        BindCredential::new(services.credentials, &gate, services.clock, services.work)
            .execute(name, binding, via_agent)?;
    Ok(messages::binding_changed(&credential))
}

/// `cred handover`: gives every stored secret to the new build at `to`; the use case decides
/// whether the seal goes with them.
fn handover(services: &Services<'_>, to: &Path, names: &[String]) -> Result<String, AppError> {
    let binary = std::fs::canonicalize(to).map_err(|error| AppError::Files {
        detail: format!("{}: {error}", to.display()),
    })?;
    let gate = services.gate();
    let ports = HandoverPorts {
        credentials: services.credentials,
        secrets: services.secrets,
        hold: services.hold_secrets,
        receiver: services.receiver,
        integrity: services.integrity,
    };
    let outcome = HandOverSecrets::new(ports, &gate).execute(&binary, names)?;
    Ok(messages::handed_over(&outcome))
}

/// `rustymem ssh`: runs one command on the credential's own host; returns its exit code.
pub(super) fn ssh(
    services: &Services<'_>,
    name: &str,
    command: &[OsString],
    only_bound: bool,
) -> Result<u8, AppError> {
    let input = SshInput {
        name: name.to_owned(),
        command: command.to_vec(),
        only_bound,
    };
    let gate = services.gate();
    SshWithSecret::new(services.credentials, services.secrets, services.ssh, &gate).execute(&input)
}

/// `cred add`: the secret, if any, comes only from standard input or a prompt without echo.
fn save_credential(
    services: &Services<'_>,
    args: &CredArgs,
    via_agent: bool,
) -> Result<String, AppError> {
    let secret = if args.secret_stdin {
        Some(secret_input(&args.name)?)
    } else {
        None
    };
    let input = SaveCredentialInput {
        name: args.name.clone(),
        topic: args.topic.clone(),
        kind: args.kind.clone(),
        host: args.host.clone(),
        port: args.port,
        username: args.user.clone(),
        note: args.note.clone(),
        secret,
        bound: args.bound,
        from_agent: via_agent,
    };
    let gate = services.gate();
    let credential = SaveCredential::new(
        services.credentials,
        services.topics,
        services.secrets,
        services.work,
        services.clock,
    )
    .guarded(&gate)
    .execute(&input)?;
    Ok(messages::saved(
        messages::Done::CredentialSaved,
        credential.name.as_str(),
    ))
}

/// `config`: list, get or set.
pub(super) fn config(
    services: &Services<'_>,
    action: Option<&ConfigAction>,
    json: bool,
) -> Result<String, AppError> {
    match action {
        None => {
            let settings = SettingsQuery::new(services.settings).load()?;
            if json {
                let pairs: std::collections::BTreeMap<&str, String> = SettingKey::ALL
                    .into_iter()
                    .map(|key| (key.as_str(), settings.value_of(key)))
                    .collect();
                views::json(&pairs)
            } else {
                Ok(render::settings(&settings))
            }
        }
        Some(ConfigAction::Get { key }) => {
            let key = SettingKey::parse(key)?;
            Ok(format!(
                "{}\n",
                SettingsQuery::new(services.settings).load()?.value_of(key)
            ))
        }
        Some(ConfigAction::Set { key, value }) => {
            let gate = services.gate();
            ChangeSetting::new(services.settings, &gate, services.work).execute(key, value)?;
            Ok(messages::saved(messages::Done::SettingSaved, key))
        }
    }
}
