//! Runs a program with a credential's secret in its environment.

use std::ffi::OsString;

use rustymem_domain::{
    Binding, CommandLine, CredentialName, DomainError, EnvVarName, Field, Reason, refused_program,
};

use super::{RevealSecret, SecretGate, find_existing};
use crate::error::{AppError, Refusal};
use crate::ports::{CredentialRepository, ProgramRunner, SecretVault};
use crate::views::SecretDelivery;

/// What `cred exec` receives.
#[derive(Debug, Clone)]
pub struct ExecInput {
    pub name: String,
    pub variable: String,
    /// Write the secret to the program's standard input instead of the variable.
    pub stdin: bool,
    /// The program followed by its arguments.
    pub command: Vec<OsString>,
}

/// Starts a program that reads the secret from an environment variable.
pub struct ExecWithSecret<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
    programs: &'a dyn ProgramRunner,
    gate: &'a SecretGate<'a>,
}

impl<'a> ExecWithSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
        programs: &'a dyn ProgramRunner,
        gate: &'a SecretGate<'a>,
    ) -> Self {
        Self {
            credentials,
            secrets,
            programs,
            gate,
        }
    }

    /// Runs the program and returns its exit code.
    pub fn execute(&self, input: &ExecInput) -> Result<u8, AppError> {
        let delivery = if input.stdin {
            SecretDelivery::StandardInput
        } else {
            SecretDelivery::Variable(EnvVarName::new(&input.variable)?)
        };
        let Some((program, args)) = input.command.split_first() else {
            return Err(DomainError::new(Field::Program, Reason::Empty).into());
        };
        let shown: Vec<String> = input
            .command
            .iter()
            .map(|part| part.to_string_lossy().into_owned())
            .collect();
        if refused_program(&shown).is_some() {
            return Err(AppError::NotApproved(Refusal::Program));
        }
        let credential = find_existing(self.credentials, &CredentialName::new(&input.name)?)?;
        if credential.binding == Binding::Bound {
            return Err(AppError::NotApproved(Refusal::Bound));
        }
        let label = CommandLine::from_parts(shown.iter().map(String::as_str));
        let secret = RevealSecret::new(self.credentials, self.secrets, self.gate)
            .for_command(&credential, label)?;
        self.programs.run(program, args, &delivery, &secret)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::ffi::OsStr;

    use rustymem_domain::{Credential, CredentialName, SecretValue, TopicName};

    use super::*;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::error::Entity;
    use crate::views::Approval;

    /// One credential with a secret that can be missing, and a runner that records its call.
    struct Fake {
        secret: Option<SecretValue>,
        binding: Binding,
        ran: RefCell<Vec<(String, usize, String, String)>>,
    }

    impl CredentialRepository for Fake {
        fn find(&self, name: &CredentialName) -> Result<Option<Credential>, AppError> {
            use rustymem_domain::{CredentialKind, SecretState, Timestamp};
            Ok(Some(Credential {
                name: name.clone(),
                topic: TopicName::new("work").unwrap(),
                kind: CredentialKind::Api,
                host: None,
                port: None,
                username: None,
                note: None,
                secret: if self.secret.is_some() {
                    SecretState::Stored
                } else {
                    SecretState::Absent
                },
                binding: self.binding,
                host_keys: None,
                created: Timestamp::from_unix_seconds(1),
                updated: Timestamp::from_unix_seconds(1),
            }))
        }
        fn upsert(&self, _: &Credential) -> Result<(), AppError> {
            Ok(())
        }
        fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
            Ok(())
        }
        fn list(&self, _: Option<&TopicName>) -> Result<Vec<Credential>, AppError> {
            Ok(Vec::new())
        }
    }

    impl SecretVault for Fake {
        fn store(&self, _: &CredentialName, _: &SecretValue) -> Result<(), AppError> {
            Ok(())
        }
        fn read(&self, _: &CredentialName) -> Result<Option<SecretValue>, AppError> {
            Ok(self.secret.clone())
        }
        fn delete(&self, _: &CredentialName) -> Result<(), AppError> {
            Ok(())
        }
    }

    impl ProgramRunner for Fake {
        fn run(
            &self,
            program: &OsStr,
            args: &[OsString],
            delivery: &SecretDelivery,
            secret: &SecretValue,
        ) -> Result<u8, AppError> {
            let target = match delivery {
                SecretDelivery::Variable(variable) => variable.as_str().to_owned(),
                SecretDelivery::StandardInput => "stdin".to_owned(),
            };
            self.ran.borrow_mut().push((
                program.to_string_lossy().into_owned(),
                args.len(),
                target,
                secret.expose().to_owned(),
            ));
            Ok(7)
        }
    }

    fn fake(secret: Option<&str>) -> Fake {
        Fake {
            secret: secret.map(|text| SecretValue::new(text).unwrap()),
            binding: Binding::Open,
            ran: RefCell::new(Vec::new()),
        }
    }

    fn input(variable: &str) -> ExecInput {
        ExecInput {
            name: "box".to_owned(),
            variable: variable.to_owned(),
            stdin: false,
            command: vec!["tool".into(), "--flag".into()],
        }
    }

    #[test]
    fn the_program_gets_the_secret_in_the_variable_and_its_code_comes_back() {
        let fake = fake(Some("p4ss"));
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        let code = ExecWithSecret::new(&fake, &fake, &fake, &gate)
            .execute(&input("TOKEN"))
            .unwrap();
        assert_eq!(
            world.log.borrow()[0]
                .request
                .command
                .as_ref()
                .unwrap()
                .as_str(),
            "tool [1 more words not logged]"
        );
        assert_eq!(code, 7);
        assert_eq!(
            fake.ran.borrow()[0],
            ("tool".to_owned(), 1, "TOKEN".to_owned(), "p4ss".to_owned())
        );
    }

    #[test]
    fn with_stdin_the_secret_goes_to_standard_input_and_the_variable_is_not_checked() {
        let fake = fake(Some("p4ss"));
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        let mut piped = input("1NOT-USED");
        piped.stdin = true;
        ExecWithSecret::new(&fake, &fake, &fake, &gate)
            .execute(&piped)
            .unwrap();
        assert_eq!(fake.ran.borrow()[0].2, "stdin");
    }

    #[test]
    fn a_missing_secret_or_a_bad_variable_runs_nothing() {
        let fake = fake(None);
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let missing = ExecWithSecret::new(&fake, &fake, &fake, &gate).execute(&input("TOKEN"));
        assert!(matches!(
            missing,
            Err(AppError::NotFound {
                entity: Entity::Secret,
                ..
            })
        ));
        let bad = ExecWithSecret::new(&fake, &fake, &fake, &gate).execute(&input("1BAD"));
        assert!(matches!(bad, Err(AppError::Invalid(_))));
        let mut empty = input("TOKEN");
        empty.command.clear();
        assert!(
            ExecWithSecret::new(&fake, &fake, &fake, &gate)
                .execute(&empty)
                .is_err()
        );
        assert!(fake.ran.borrow().is_empty());
        assert!(world.log.borrow().is_empty());
    }

    #[test]
    fn a_shell_or_an_environment_printer_never_gets_the_secret() {
        let fake = fake(Some("p4ss"));
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let mut shell = input("TOKEN");
        shell.command = vec![
            "sshpass".into(),
            "-e".into(),
            "sh".into(),
            "-c".into(),
            "x".into(),
        ];
        let refused = ExecWithSecret::new(&fake, &fake, &fake, &gate).execute(&shell);
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Program))
        ));
        assert!(fake.ran.borrow().is_empty());
        assert!(world.log.borrow().is_empty());
    }

    #[test]
    fn a_bound_credential_never_reaches_a_program() {
        let mut fake = fake(Some("p4ss"));
        fake.binding = Binding::Bound;
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let refused = ExecWithSecret::new(&fake, &fake, &fake, &gate).execute(&input("TOKEN"));
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Bound))
        ));
        assert!(fake.ran.borrow().is_empty());
        assert!(world.log.borrow().is_empty());
    }

    #[test]
    fn a_denied_request_runs_nothing_and_is_logged() {
        let fake = fake(Some("p4ss"));
        let world = GateWorld::confirming(Approval::Denied);
        let gate = world.gate();
        let refused = ExecWithSecret::new(&fake, &fake, &fake, &gate).execute(&input("TOKEN"));
        assert!(matches!(
            refused,
            Err(AppError::NotApproved(Refusal::Denied))
        ));
        assert!(fake.ran.borrow().is_empty());
        assert_eq!(world.outcomes(), ["denied"]);
    }
}
