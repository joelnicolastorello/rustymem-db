//! Claude Code hook entry points; they never fail the session.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rustymem_application::{
    AppError, MemoryQueries, ObserveStop, PruneSessions, RunDailyBackup, StopInput,
};
use rustymem_domain::{AutosaveDecision, StopState};
use serde::Deserialize;

use crate::cli::HookEvent;
use crate::commands::{Services, piped_input, report, write_out};
use crate::{messages, render};

/// The fields of the hook JSON that matter here; the rest is ignored.
#[derive(Debug, Default, Deserialize)]
struct HookInput {
    session_id: Option<String>,
    transcript_path: Option<PathBuf>,
    stop_hook_active: Option<bool>,
}

/// Runs a hook: errors go to standard error and the exit code is always 0; a session that starts
/// without memory is also told so on standard output, which the assistant reads.
pub(crate) fn run(event: HookEvent, services: &Services<'_>) -> ExitCode {
    let input = read_input();
    let text = match event {
        HookEvent::SessionStart => session_start(services).unwrap_or_else(|error| {
            let detail = messages::error(&error);
            report(&detail);
            messages::memory_unavailable(&detail)
        }),
        HookEvent::Stop => stop(services, &input).unwrap_or_else(|error| {
            report(&messages::error(&error));
            String::new()
        }),
    };
    if let Err(error) = write_out(&text) {
        report(&error.to_string());
    }
    ExitCode::SUCCESS
}

/// Reads the hook JSON; a missing or unreadable one counts as empty.
fn read_input() -> HookInput {
    piped_input()
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

/// Prints the index after forgetting old sessions and taking the daily backup; a failed backup
/// is added to the index so the assistant can tell the user.
fn session_start(services: &Services<'_>) -> Result<String, AppError> {
    if let Err(error) = PruneSessions::new(services.sessions, services.clock).execute() {
        report(&messages::error(&error));
    }
    let backup = RunDailyBackup::new(
        services.settings,
        services.database,
        services.backups,
        services.clock,
    )
    .execute();
    let index = MemoryQueries::new(services.memories, services.topics, services.settings)
        .session_index()?;
    let mut text = render::index(&index);
    if let Err(error) = backup {
        let detail = messages::error(&error);
        report(&detail);
        text.push_str(&messages::backup_failed(&detail));
    }
    Ok(text)
}

/// Blocks the stop once with a reminder when the session worked long without saving.
fn stop(services: &Services<'_>, input: &HookInput) -> Result<String, AppError> {
    let (Some(session_id), Some(transcript)) = (&input.session_id, &input.transcript_path) else {
        return Ok(String::new());
    };
    if !is_transcript(transcript) {
        return Ok(String::new());
    }
    let stop = if input.stop_hook_active == Some(true) {
        StopState::Continuing
    } else {
        StopState::Fresh
    };
    let stop_input = StopInput {
        session_id: session_id.clone(),
        transcript: transcript.clone(),
        stop,
    };
    let decision = ObserveStop::new(
        services.sessions,
        services.transcripts,
        services.settings,
        services.clock,
    )
    .execute(&stop_input)?;
    if decision == AutosaveDecision::Continue {
        return Ok(String::new());
    }
    let block = serde_json::json!({ "decision": "block", "reason": messages::AUTOSAVE_REMINDER });
    Ok(format!("{block}\n"))
}

/// Only absolute paths to `.jsonl` files are read.
fn is_transcript(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
}
