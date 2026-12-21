//! Starts programs as child processes.

#[cfg(unix)]
mod askpass;
mod handover;
pub use handover::is_old_handover_scratch;
mod http;
mod keyscan;
mod mask;
#[cfg(unix)]
mod ssh;
#[cfg(not(unix))]
mod ssh_elsewhere;

use std::ffi::{OsStr, OsString};
use std::io::{Read, Write};
use std::process::{Command, ExitStatus, Stdio};
use std::thread::JoinHandle;

use rustymem_application::{AppError, ProgramRunner, SecretDelivery};
use rustymem_domain::SecretValue;

#[cfg(unix)]
pub use askpass::answer_askpass;
use mask::Masker;

/// The only search path the child gets.
pub(crate) const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Variables passed on from our environment; nothing else is (no `DYLD_*`, `LD_*`, `DISPLAY` or
/// the caller's `SSH_ASKPASS`).
pub(crate) const KEPT: [&str; 4] = ["HOME", "USER", "LOGNAME", "LANG"];

/// Runs a program directly, without a shell, with the secret in one variable. Its output passes
/// through rustymem, which hides the secret wherever the program prints it, so whoever reads the
/// output (an assistant, a log) never sees it.
pub struct ChildPrograms;

impl ProgramRunner for ChildPrograms {
    fn run(
        &self,
        program: &OsStr,
        args: &[OsString],
        delivery: &SecretDelivery,
        secret: &SecretValue,
    ) -> Result<u8, AppError> {
        let mut command = Command::new(program);
        command.args(args);
        if let SecretDelivery::Variable(variable) = delivery {
            command.env(variable.as_str(), secret.expose());
        }
        let line = zeroize::Zeroizing::new(format!("{}\n", secret.expose()));
        let input = (*delivery == SecretDelivery::StandardInput).then_some(line.as_str());
        run_masked(command, program, input, secret)
    }
}

/// Starts the command with its output piped through the masker and, when given, `input` on its
/// standard input; returns its exit code.
fn run_masked(
    mut command: Command,
    program: &OsStr,
    input: Option<&str>,
    secret: &SecretValue,
) -> Result<u8, AppError> {
    let failed = |error: std::io::Error| AppError::Program {
        program: program.to_string_lossy().into_owned(),
        detail: error.to_string(),
    };
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    if input.is_some() {
        command.stdin(Stdio::piped());
    }
    let mut child = command.spawn().map_err(failed)?;
    if let (Some(mut pipe), Some(text)) = (child.stdin.take(), input) {
        // A few short lines fit the pipe, so this never waits; the pipe closes when dropped.
        pipe.write_all(text.as_bytes()).ok();
    }
    let hidden = secret.expose().as_bytes();
    let out = child
        .stdout
        .take()
        .map(|pipe| forward(pipe, std::io::stdout(), hidden));
    let err = child
        .stderr
        .take()
        .map(|pipe| forward(pipe, std::io::stderr(), hidden));
    let status = child.wait().map_err(failed)?;
    for copier in [out, err].into_iter().flatten() {
        // A copier that failed lost only output; the exit code still tells how the run ended.
        copier.join().ok();
    }
    Ok(exit_code(status))
}

/// Copies a child's output to ours on a thread of its own, hiding the secret.
fn forward(
    mut from: impl Read + Send + 'static,
    mut to: impl Write + Send + 'static,
    secret: &[u8],
) -> JoinHandle<()> {
    let mut masker = Masker::new(secret);
    std::thread::spawn(move || {
        let mut buffer = [0_u8; 8192];
        let mut open = true;
        loop {
            let read = match from.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(read) => read,
            };
            // Once our side is closed the child's output is still read and dropped, so a full
            // pipe never blocks it.
            let shown = masker.push(&buffer[..read]);
            open = open && to.write_all(&shown).is_ok() && to.flush().is_ok();
        }
        // The end of the stream: what was held cannot be the whole secret.
        if open {
            to.write_all(&masker.finish()).ok();
            to.flush().ok();
        }
    })
}

/// The exit code of a child; 128 plus the signal that ended it on Unix.
pub(crate) fn exit_code(status: ExitStatus) -> u8 {
    if let Some(code) = status.code() {
        return u8::try_from(code).unwrap_or(1);
    }
    signal_of(status).map_or(1, |signal| u8::try_from(128 + signal).unwrap_or(1))
}

#[cfg(unix)]
// The signal that ended a child, if any.
fn signal_of(status: ExitStatus) -> Option<i32> {
    std::os::unix::process::ExitStatusExt::signal(&status)
}

#[cfg(not(unix))]
// Other systems report no signals.
fn signal_of(_: ExitStatus) -> Option<i32> {
    None
}

#[cfg(test)]
mod tests {
    use rustymem_domain::EnvVarName;

    use super::*;

    #[cfg(unix)]
    fn run_with(script: &str, delivery: &SecretDelivery) -> Result<u8, AppError> {
        ChildPrograms.run(
            OsStr::new("sh"),
            &[OsString::from("-c"), OsString::from(script)],
            delivery,
            &SecretValue::new("s3cret").unwrap(),
        )
    }

    #[cfg(unix)]
    fn run(script: &str) -> Result<u8, AppError> {
        let variable = EnvVarName::new("RUSTYMEM_TEST_VAR").unwrap();
        run_with(script, &SecretDelivery::Variable(variable))
    }

    #[cfg(unix)]
    #[test]
    fn with_stdin_the_secret_is_the_only_input_line_and_not_in_the_environment() {
        let script =
            "read line; test \"$line\" = s3cret && test -z \"$RUSTYMEM_TEST_VAR\" && ! read more";
        assert_eq!(run_with(script, &SecretDelivery::StandardInput).unwrap(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn the_child_sees_the_secret_and_its_exit_code_comes_back() {
        assert_eq!(run("test \"$RUSTYMEM_TEST_VAR\" = s3cret").unwrap(), 0);
        assert_eq!(run("exit 7").unwrap(), 7);
    }

    #[cfg(unix)]
    #[test]
    fn a_program_that_prints_the_secret_runs_and_ends_normally() {
        // The mask itself is checked in `mask`; here the piped run must still finish and report.
        assert_eq!(run("echo \"$RUSTYMEM_TEST_VAR\"; exit 3").unwrap(), 3);
    }

    #[cfg(unix)]
    #[test]
    fn a_signal_gives_128_plus_its_number() {
        assert_eq!(run("kill -TERM $$").unwrap(), 143);
    }

    #[test]
    fn a_program_that_does_not_exist_is_a_clear_error() {
        let result = ChildPrograms.run(
            OsStr::new("rustymem-no-such-program"),
            &[],
            &SecretDelivery::Variable(EnvVarName::new("X").unwrap()),
            &SecretValue::new("s3cret").unwrap(),
        );
        assert!(
            matches!(result, Err(AppError::Program { ref program, .. }) if program == "rustymem-no-such-program")
        );
    }
}
