//! `rustymem http`, `cred pin`, `cred seal` and `cred log --verify` (decision 0025).

use std::io::{IsTerminal, Read};

use rustymem_application::{
    AppError, HttpInput, HttpWithSecret, PinHostKeys, PinSource, SealState,
};

use super::{Services, piped_input};
use crate::messages;

/// The largest request body read from standard input.
const MAX_BODY_BYTES: u64 = 16 * 1024 * 1024;

/// What `rustymem http` was given on the command line.
pub(super) struct HttpArgs<'a> {
    pub name: &'a str,
    pub path: &'a str,
    pub method: &'a str,
    pub headers: &'a [String],
    pub auth: &'a str,
    pub data_stdin: bool,
}

/// `rustymem http`: one request to the credential's own host; returns curl's exit code.
pub(super) fn http(
    services: &Services<'_>,
    args: &HttpArgs<'_>,
    only_bound: bool,
) -> Result<u8, AppError> {
    let body = if args.data_stdin { Some(body()?) } else { None };
    let input = HttpInput {
        name: args.name.to_owned(),
        method: args.method.to_owned(),
        path: args.path.to_owned(),
        headers: args.headers.to_vec(),
        auth: args.auth.to_owned(),
        body,
        only_bound,
    };
    let gate = services.gate();
    HttpWithSecret::new(services.credentials, services.secrets, services.http, &gate)
        .execute(&input)
}

// The request body from standard input; a terminal gives none.
fn body() -> Result<Vec<u8>, AppError> {
    let stdin = std::io::stdin();
    let mut bytes = Vec::new();
    if !stdin.is_terminal() {
        stdin
            .lock()
            .take(MAX_BODY_BYTES)
            .read_to_end(&mut bytes)
            .map_err(|error| AppError::Files {
                detail: error.to_string(),
            })?;
    }
    Ok(bytes)
}

/// `cred pin`: scans, reads or clears the host keys.
pub(super) fn pin(
    services: &Services<'_>,
    name: &str,
    keys_stdin: bool,
    clear: bool,
) -> Result<String, AppError> {
    let source = if clear {
        PinSource::Clear
    } else if keys_stdin {
        PinSource::Given(piped_input()?)
    } else {
        PinSource::Scan
    };
    let gate = services.gate();
    let outcome = PinHostKeys::new(
        services.credentials,
        services.scanner,
        services.clock,
        &gate,
    )
    .execute(name, &source)?;
    Ok(messages::pinned(&outcome))
}

/// `cred seal`: seals the security state after the owner approves.
pub(super) fn seal(services: &Services<'_>) -> Result<String, AppError> {
    let gate = services.gate();
    SealState::new(services.integrity, &gate).execute()?;
    Ok(messages::SEALED.to_owned())
}

/// `cred log --verify`: whether the sealed entries still follow each other.
pub(super) fn verify_log(services: &Services<'_>) -> Result<String, AppError> {
    let gate = services.gate();
    let chain = SealState::new(services.integrity, &gate).verify_log()?;
    Ok(messages::log_chain(chain))
}
