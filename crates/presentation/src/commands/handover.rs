//! `cred handover`, its receiving side and `cred claim`: where a database's secrets are kept
//! (decisions 0024 and 0029).

use std::path::{Path, PathBuf};

use rustymem_application::{
    AppError, EntryAddress, HandOverSecrets, HandoverPorts, MoveSharedSecrets, ReceiveSecret,
    SecretNamespace, handover_receipt,
};
use rustymem_domain::{CredentialName, Field, SECRET_MAX_BYTES};

use super::{Environment, Services};
use crate::cli::{CredAction, CredArgs};
use crate::messages;

/// `cred handover`, `cred receive` and `cred claim`.
pub(super) fn run(services: &Services<'_>, action: &CredAction) -> Result<String, AppError> {
    match action {
        CredAction::Handover {
            to,
            in_place,
            shared,
            names,
        } => handover(
            services,
            &HandoverRequest {
                to: to.as_deref(),
                in_place: *in_place,
                shared: *shared,
                names,
            },
        ),
        CredAction::Receive {
            name,
            namespace,
            version,
        } => receive(services, name, namespace.as_deref(), *version),
        _ => claim(services),
    }
}

/// What `cred handover` was asked to do.
struct HandoverRequest<'r> {
    pub to: Option<&'r Path>,
    pub in_place: bool,
    pub shared: bool,
    pub names: &'r [String],
}

/// `cred handover`: to a new build, back to an older one (`--shared`), or out of the shared
/// service with this build (`--in-place`); the use case decides whether the seal goes along.
fn handover(services: &Services<'_>, request: &HandoverRequest<'_>) -> Result<String, AppError> {
    if request.in_place {
        let outcome = MoveSharedSecrets::new(services.credentials, services.secrets, services.work)
            .execute()?;
        return Ok(messages::vault::moved_in_place(&outcome));
    }
    let binary = binary(request.to)?;
    let gate = services.gate();
    let ports = HandoverPorts {
        credentials: services.credentials,
        secrets: services.secrets,
        receiver: services.receiver,
        integrity: services.integrity,
        work: services.work,
    };
    let use_case = HandOverSecrets::new(ports, &gate);
    let outcome = if request.shared {
        use_case.back_to_shared(&binary, request.names)?
    } else {
        use_case.execute(&binary, request.names)?
    };
    Ok(messages::handed_over(&outcome))
}

// The full path of the build to give the secrets to.
fn binary(to: Option<&Path>) -> Result<PathBuf, AppError> {
    let to = to.ok_or_else(|| AppError::Files {
        detail: "--to BINARY is needed".to_owned(),
    })?;
    std::fs::canonicalize(to).map_err(|error| AppError::Files {
        detail: format!("{}: {error}", to.display()),
    })
}

/// `cred receive`: standard input, byte for byte, into the reserved entry (or the shared
/// service), then the receipt line.
pub(super) fn receive(
    services: &Services<'_>,
    name: &str,
    namespace: Option<&str>,
    version: Option<u64>,
) -> Result<String, AppError> {
    let at = match (namespace, version) {
        (Some(namespace), Some(version)) => Some(EntryAddress::parse(namespace, version)?),
        _ => None,
    };
    let limit = u64::try_from(SECRET_MAX_BYTES).unwrap_or(u64::MAX);
    let bytes = super::read_limited(std::io::stdin().lock(), limit, Field::Secret)?;
    let secret = String::from_utf8(bytes).map_err(|_| AppError::Files {
        detail: "standard input is not UTF-8".to_owned(),
    })?;
    let kept = ReceiveSecret::new(services.entries).execute(name, at.as_ref(), &secret)?;
    Ok(handover_receipt(&CredentialName::new(name)?, kept))
}

/// The receiving side of a handover from rustymem 0.8, which runs `cred add NAME --secret-stdin`
/// on a new throwaway database: the secret goes to the shared service the next `cred handover
/// --in-place` reads, never to that database; `None` for every other command.
pub(super) fn old_sender(
    services: &Services<'_>,
    action: &CredAction,
    environment: &Environment,
) -> Option<Result<String, AppError>> {
    match action {
        CredAction::Add(args) if environment.old_handover && bare_secret(args) => {
            Some(receive(services, &args.name, None, None))
        }
        _ => None,
    }
}

// Whether `cred add` carries only a name and a secret, as rustymem 0.8 runs it.
fn bare_secret(args: &CredArgs) -> bool {
    args.secret_stdin
        && !args.bound
        && args.topic.is_none()
        && args.kind.is_none()
        && args.host.is_none()
        && args.port.is_none()
        && args.user.is_none()
        && args.note.is_none()
}

/// `cred claim`: this file is where the database's keychain entries live from now on.
fn claim(services: &Services<'_>) -> Result<String, AppError> {
    let summary = SecretNamespace::new(services.secrets).claim()?;
    Ok(messages::vault::claimed(&summary))
}
