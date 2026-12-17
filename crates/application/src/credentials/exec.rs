//! Runs a program with a credential's secret in its environment.

use std::ffi::OsString;

use rustymem_domain::{DomainError, EnvVarName, Field, Reason};

use super::CredentialQueries;
use crate::error::AppError;
use crate::ports::{CredentialRepository, ProgramRunner, SecretVault};

/// What `cred exec` receives.
#[derive(Debug, Clone)]
pub struct ExecInput {
    pub name: String,
    pub variable: String,
    /// The program followed by its arguments.
    pub command: Vec<OsString>,
}

/// Starts a program that reads the secret from an environment variable.
pub struct ExecWithSecret<'a> {
    credentials: &'a dyn CredentialRepository,
    secrets: &'a dyn SecretVault,
    programs: &'a dyn ProgramRunner,
}

impl<'a> ExecWithSecret<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        secrets: &'a dyn SecretVault,
        programs: &'a dyn ProgramRunner,
    ) -> Self {
        Self {
            credentials,
            secrets,
            programs,
        }
    }

    /// Runs the program and returns its exit code.
    pub fn execute(&self, input: &ExecInput) -> Result<u8, AppError> {
        let variable = EnvVarName::new(&input.variable)?;
        let Some((program, args)) = input.command.split_first() else {
            return Err(DomainError::new(Field::Program, Reason::Empty).into());
        };
        let secret = CredentialQueries::new(self.credentials, self.secrets).reveal(&input.name)?;
        self.programs.run(program, args, &variable, &secret)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::ffi::OsStr;

    use rustymem_domain::{Credential, CredentialName, SecretValue, TopicName};

    use super::*;
    use crate::error::Entity;

    /// One credential with a secret that can be missing, and a runner that records its call.
    struct Fake {
        secret: Option<SecretValue>,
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
                secret: SecretState::Absent,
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
            variable: &EnvVarName,
            secret: &SecretValue,
        ) -> Result<u8, AppError> {
            self.ran.borrow_mut().push((
                program.to_string_lossy().into_owned(),
                args.len(),
                variable.as_str().to_owned(),
                secret.expose().to_owned(),
            ));
            Ok(7)
        }
    }

    fn fake(secret: Option<&str>) -> Fake {
        Fake {
            secret: secret.map(|text| SecretValue::new(text).unwrap()),
            ran: RefCell::new(Vec::new()),
        }
    }

    fn input(variable: &str) -> ExecInput {
        ExecInput {
            name: "box".to_owned(),
            variable: variable.to_owned(),
            command: vec!["tool".into(), "--flag".into()],
        }
    }

    #[test]
    fn the_program_gets_the_secret_in_the_variable_and_its_code_comes_back() {
        let fake = fake(Some("p4ss"));
        let code = ExecWithSecret::new(&fake, &fake, &fake)
            .execute(&input("TOKEN"))
            .unwrap();
        assert_eq!(code, 7);
        assert_eq!(
            fake.ran.borrow()[0],
            ("tool".to_owned(), 1, "TOKEN".to_owned(), "p4ss".to_owned())
        );
    }

    #[test]
    fn a_missing_secret_or_a_bad_variable_runs_nothing() {
        let fake = fake(None);
        let missing = ExecWithSecret::new(&fake, &fake, &fake).execute(&input("TOKEN"));
        assert!(matches!(
            missing,
            Err(AppError::NotFound {
                entity: Entity::Secret,
                ..
            })
        ));
        let bad = ExecWithSecret::new(&fake, &fake, &fake).execute(&input("1BAD"));
        assert!(matches!(bad, Err(AppError::Invalid(_))));
        let mut empty = input("TOKEN");
        empty.command.clear();
        assert!(
            ExecWithSecret::new(&fake, &fake, &fake)
                .execute(&empty)
                .is_err()
        );
        assert!(fake.ran.borrow().is_empty());
    }
}
