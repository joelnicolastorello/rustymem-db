//! `rustymem ssh` needs the Unix askpass channel; elsewhere it says so.

use std::ffi::OsString;

use rustymem_application::{AppError, SshConnector, SshTarget};
use rustymem_domain::SecretValue;

use super::ChildPrograms;

impl SshConnector for ChildPrograms {
    fn run(&self, _: &SshTarget, _: &[OsString], _: &SecretValue) -> Result<u8, AppError> {
        Err(AppError::Program {
            program: "ssh".to_owned(),
            detail: "rustymem ssh works on macOS and Linux only".to_owned(),
        })
    }
}
