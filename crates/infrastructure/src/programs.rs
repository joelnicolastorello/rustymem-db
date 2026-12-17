//! Starts programs as child processes.

use std::ffi::{OsStr, OsString};
use std::process::{Command, ExitStatus};

use rustymem_application::{AppError, ProgramRunner};
use rustymem_domain::{EnvVarName, SecretValue};

/// Runs a program directly, without a shell, sharing the terminal and the environment.
pub struct ChildPrograms;

impl ProgramRunner for ChildPrograms {
    fn run(
        &self,
        program: &OsStr,
        args: &[OsString],
        variable: &EnvVarName,
        secret: &SecretValue,
    ) -> Result<u8, AppError> {
        let status = Command::new(program)
            .args(args)
            .env(variable.as_str(), secret.expose())
            .status()
            .map_err(|error| AppError::Program {
                program: program.to_string_lossy().into_owned(),
                detail: error.to_string(),
            })?;
        Ok(exit_code(status))
    }
}

/// The exit code of a child; 128 plus the signal that ended it on Unix.
fn exit_code(status: ExitStatus) -> u8 {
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
    use super::*;

    #[cfg(unix)]
    fn run(script: &str) -> Result<u8, AppError> {
        ChildPrograms.run(
            OsStr::new("sh"),
            &[OsString::from("-c"), OsString::from(script)],
            &EnvVarName::new("RUSTYMEM_TEST_VAR").unwrap(),
            &SecretValue::new("s3cret").unwrap(),
        )
    }

    #[cfg(unix)]
    #[test]
    fn the_child_sees_the_secret_and_its_exit_code_comes_back() {
        assert_eq!(run("test \"$RUSTYMEM_TEST_VAR\" = s3cret").unwrap(), 0);
        assert_eq!(run("exit 7").unwrap(), 7);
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
            &EnvVarName::new("X").unwrap(),
            &SecretValue::new("s3cret").unwrap(),
        );
        assert!(
            matches!(result, Err(AppError::Program { ref program, .. }) if program == "rustymem-no-such-program")
        );
    }
}
