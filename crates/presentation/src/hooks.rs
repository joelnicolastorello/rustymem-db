//! Claude Code hook entry points; they never fail the session.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use rustymem_application::{
    AppError, IndexQueries, ObserveInput, ObserveTranscript, PruneSessions, RunDailyBackup,
};
use rustymem_domain::{AutosaveDecision, Moment};
use serde::Deserialize;

use crate::cli::HookEvent;
use crate::commands::{Environment, Services, piped_input, report, write_out};
use crate::{messages, render};

/// The fields of the hook JSON that matter here; the rest is ignored.
#[derive(Debug, Default, Deserialize)]
struct HookInput {
    session_id: Option<String>,
    transcript_path: Option<PathBuf>,
    source: Option<String>,
    cwd: Option<PathBuf>,
}

/// Runs a hook: errors go to standard error and the exit code is always 0; a session that starts
/// without memory is also told so on standard output, which the assistant reads.
pub(crate) fn run(
    event: HookEvent,
    services: &Services<'_>,
    environment: &Environment,
) -> ExitCode {
    let input = read_input();
    let text = match event {
        HookEvent::SessionStart => {
            session_start(services, environment, &input).unwrap_or_else(|error| {
                let detail = messages::error(&error);
                report(&detail);
                messages::memory_unavailable(&detail)
            })
        }
        HookEvent::Stop => quiet(observe(services, &input, Moment::TurnEnded), false),
        HookEvent::UserPromptSubmit => {
            quiet(observe(services, &input, Moment::PromptSubmitted), true)
        }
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
fn session_start(
    services: &Services<'_>,
    environment: &Environment,
    input: &HookInput,
) -> Result<String, AppError> {
    if let Err(error) = PruneSessions::new(services.sessions, services.clock).execute() {
        report(&messages::error(&error));
    }
    let backup = RunDailyBackup::new(
        services.settings,
        services.database,
        services.backups,
        services.clock,
    )
    .execute(&environment.backup_owner);
    let index = IndexQueries::new(
        services.memories,
        services.topics,
        services.credentials,
        services.settings,
    )
    .session_index(input.cwd.as_deref())?;
    let mut text = render::index(&index);
    if let Err(error) = backup {
        let detail = messages::error(&error);
        report(&detail);
        text.push_str(&messages::backup_failed(&detail));
    }
    if input.source.as_deref() == Some("compact") {
        match observe(services, input, Moment::Compacted) {
            Ok(AutosaveDecision::Remind) => text.push_str(messages::AUTOSAVE_AFTER_COMPACTION),
            Ok(AutosaveDecision::Continue) => {}
            Err(error) => report(&messages::error(&error)),
        }
    }
    Ok(text)
}

/// The reminder text when asked to give it and the decision is to remind; errors go to standard
/// error and leave the output empty.
fn quiet(decision: Result<AutosaveDecision, AppError>, remind: bool) -> String {
    match decision {
        Ok(AutosaveDecision::Remind) if remind => format!("{}\n", messages::AUTOSAVE_REMINDER),
        Ok(_) => String::new(),
        Err(error) => {
            report(&messages::error(&error));
            String::new()
        }
    }
}

/// Reads the new transcript activity and applies the autosave policy; without a valid session
/// and transcript there is nothing to observe.
fn observe(
    services: &Services<'_>,
    input: &HookInput,
    moment: Moment,
) -> Result<AutosaveDecision, AppError> {
    let (Some(session_id), Some(transcript)) = (&input.session_id, &input.transcript_path) else {
        return Ok(AutosaveDecision::Continue);
    };
    if !is_transcript(transcript) {
        return Ok(AutosaveDecision::Continue);
    }
    let observed = ObserveInput {
        session_id: session_id.clone(),
        transcript: transcript.clone(),
        moment,
    };
    ObserveTranscript::new(
        services.sessions,
        services.transcripts,
        services.settings,
        services.clock,
    )
    .execute(&observed)
}

/// Only absolute paths to `.jsonl` files are read.
fn is_transcript(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
}
