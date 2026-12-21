//! Use case: pin the ssh host keys of a credential, so `rustymem ssh` accepts no other.

use rustymem_domain::{
    CommandLine, Credential, CredentialName, DomainError, Field, Host, HostKeys, Reason,
    SecretAction, SecretRequest,
};

use super::{SecretGate, find_existing};
use crate::error::AppError;
use crate::ports::{Clock, CredentialRepository, HostKeyScanner, UnitOfWork};
use crate::transaction::in_transaction;
use crate::views::Pinned;

/// Longest question about a pin: room for the fingerprints of eight keys before and after.
const SUMMARY_MAX: usize = 1800;

/// What the question says of old keys whose fingerprints cannot be worked out.
const UNREADABLE: &str = "unreadable keys";

/// Where the keys come from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PinSource {
    /// Asked from the host now (`ssh-keyscan`).
    Scan,
    /// Given by the owner, as `ssh-keyscan` or a known-hosts file prints them.
    Given(String),
    /// Remove the pins.
    Clear,
}

/// Pins, replaces or clears the host keys; the owner's first pin needs no approval, a change
/// and anything an assistant does to them do.
pub struct PinHostKeys<'a> {
    credentials: &'a dyn CredentialRepository,
    scanner: &'a dyn HostKeyScanner,
    clock: &'a dyn Clock,
    gate: &'a SecretGate<'a>,
    work: &'a dyn UnitOfWork,
}

impl<'a> PinHostKeys<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        credentials: &'a dyn CredentialRepository,
        scanner: &'a dyn HostKeyScanner,
        clock: &'a dyn Clock,
        gate: &'a SecretGate<'a>,
        work: &'a dyn UnitOfWork,
    ) -> Self {
        Self {
            credentials,
            scanner,
            clock,
            gate,
            work,
        }
    }

    /// Reads or parses the keys and works out every fingerprint, old and new, before anyone is
    /// asked, outside any transaction; then saves only if the credential is still the one
    /// decided on. The owner is asked when pinned keys change or go, and when an assistant
    /// (`from_agent`) changes the trust in any way, its first pin included; the question names
    /// the host, port, where the keys came from and the fingerprints before and after.
    pub fn execute(
        &self,
        name: &str,
        source: &PinSource,
        from_agent: bool,
    ) -> Result<Pinned, AppError> {
        let decided = find_existing(self.credentials, &CredentialName::new(name)?)?;
        let mut credential = decided.clone();
        let Some(host) = credential.host.clone() else {
            return Err(DomainError::new(Field::Host, Reason::Empty).into());
        };
        let keys = match source {
            PinSource::Scan => Some(HostKeys::parse(
                &self.scanner.scan(&host, credential.port)?,
            )?),
            PinSource::Given(text) => Some(HostKeys::parse(text)?),
            PinSource::Clear => None,
        };
        let changes = credential.host_keys != keys;
        let fingerprints = self.fingerprints(keys.as_ref())?;
        if changes && (from_agent || credential.host_keys.is_some()) {
            self.ask_owner(&credential, &host, source, &fingerprints)?;
        }
        credential.host_keys = keys;
        credential.updated = self.clock.now();
        in_transaction(self.work, || {
            if self.credentials.find(&decided.name)?.as_ref() != Some(&decided) {
                return Err(AppError::Conflict);
            }
            self.credentials.upsert(&credential)
        })?;
        Ok(Pinned {
            name: credential.name,
            fingerprints,
        })
    }

    // Asks the owner about the change, naming the host, port, source and every fingerprint before
    // and after; a question too long to show whole is refused before anyone is asked.
    fn ask_owner(
        &self,
        credential: &Credential,
        host: &Host,
        source: &PinSource,
        fingerprints: &[String],
    ) -> Result<(), AppError> {
        let before = self
            .fingerprints(credential.host_keys.as_ref())
            .map_or_else(|_| UNREADABLE.to_owned(), |before| listed(&before));
        let port = credential
            .port
            .map_or_else(|| "22".to_owned(), |port| port.get().to_string());
        let summary = format!(
            "{}:{port} from {}: {before} to {}",
            host.as_str(),
            source_word(source),
            listed(fingerprints)
        );
        let command = CommandLine::from_text_up_to(&summary, SUMMARY_MAX);
        if command.is_cut() {
            return Err(
                DomainError::new(Field::HostKeys, Reason::TooLong { max: SUMMARY_MAX }).into(),
            );
        }
        self.gate
            .admit(SecretRequest {
                action: SecretAction::Repin,
                credential: Some(credential.name.clone()),
                command: Some(command),
            })
            .map(drop)
    }

    // The fingerprints of some keys; none for no keys.
    fn fingerprints(&self, keys: Option<&HostKeys>) -> Result<Vec<String>, AppError> {
        keys.map_or_else(|| Ok(Vec::new()), |keys| self.scanner.fingerprints(keys))
    }
}

/// Where the keys came from, for the question.
const fn source_word(source: &PinSource) -> &'static str {
    match source {
        PinSource::Scan => "a scan",
        PinSource::Given(_) => "standard input",
        PinSource::Clear => "clear",
    }
}

/// Fingerprints joined with commas, or `none`.
fn listed(fingerprints: &[String]) -> String {
    if fingerprints.is_empty() {
        "none".to_owned()
    } else {
        fingerprints.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{Host, Port};

    use super::*;
    use crate::credentials::fakes::Shelf;
    use crate::credentials::gate::fakes::GateWorld;
    use crate::views::Approval;

    const KEY: &str =
        "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIOMqqnkVzrm0SdG6UOoqKLsabgH5C9okWi0dh2l9GKJl";

    impl HostKeyScanner for Shelf {
        fn scan(&self, _: &Host, _: Option<Port>) -> Result<String, AppError> {
            Ok(KEY.to_owned())
        }
        fn fingerprints(&self, _: &HostKeys) -> Result<Vec<String>, AppError> {
            Ok(vec!["SHA256:x".to_owned()])
        }
    }

    #[test]
    fn a_credential_changed_during_the_scan_is_not_overwritten() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        shelf.raced.set(true);
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let raced = PinHostKeys::new(&shelf, &shelf, &world, &gate, &shelf).execute(
            "box",
            &PinSource::Scan,
            false,
        );
        assert!(matches!(raced, Err(AppError::Conflict)));
        assert!(shelf.stored().host_keys.is_none());
        assert_eq!(shelf.stored().note.unwrap().as_str(), "changed");
        PinHostKeys::new(&shelf, &shelf, &world, &gate, &shelf)
            .execute("box", &PinSource::Scan, false)
            .unwrap();
        assert!(shelf.stored().host_keys.is_some());
    }

    #[test]
    fn an_assistant_asks_even_for_the_first_pin_and_the_owner_sees_the_fingerprints() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let no = GateWorld::new(Approval::Denied);
        let gate = no.gate();
        let refused = PinHostKeys::new(&shelf, &shelf, &no, &gate, &shelf).execute(
            "box",
            &PinSource::Given(KEY.to_owned()),
            true,
        );
        assert!(refused.is_err());
        assert!(shelf.stored().host_keys.is_none(), "the trust is unchanged");
        let asked = no.log.borrow()[0].request.command.clone().unwrap();
        assert_eq!(
            asked.as_str(),
            "10.0.0.5:2222 from standard input: none to SHA256:x"
        );
        let owner = GateWorld::new(Approval::Denied);
        let gate = owner.gate();
        PinHostKeys::new(&shelf, &shelf, &owner, &gate, &shelf)
            .execute("box", &PinSource::Given(KEY.to_owned()), false)
            .unwrap();
        assert_eq!(owner.asked.get(), 0, "the owner's first pin asks nobody");
        let cleared = PinHostKeys::new(&shelf, &shelf, &owner, &gate, &shelf).execute(
            "box",
            &PinSource::Clear,
            false,
        );
        assert!(cleared.is_err());
        let asked = owner.log.borrow()[0].request.command.clone().unwrap();
        assert_eq!(asked.as_str(), "10.0.0.5:2222 from clear: SHA256:x to none");
    }

    /// A scanner whose fingerprints are what the test gives.
    struct Fingerprints(Result<Vec<String>, ()>);

    impl HostKeyScanner for Fingerprints {
        fn scan(&self, _: &Host, _: Option<Port>) -> Result<String, AppError> {
            Ok(KEY.to_owned())
        }
        fn fingerprints(&self, _: &HostKeys) -> Result<Vec<String>, AppError> {
            self.0
                .clone()
                .map_err(|()| DomainError::new(Field::HostKeys, Reason::Unknown).into())
        }
    }

    #[test]
    fn the_question_shows_every_fingerprint_being_accepted() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let eight: Vec<String> = (0..8)
            .map(|at| format!("ecdsa-sha2-nistp256 SHA256:{at}{}", "a".repeat(42)))
            .collect();
        let world = GateWorld::new(Approval::Denied);
        let gate = world.gate();
        let refused = PinHostKeys::new(
            &shelf,
            &Fingerprints(Ok(eight.clone())),
            &world,
            &gate,
            &shelf,
        )
        .execute("box", &PinSource::Scan, true);
        assert!(refused.is_err(), "denied by the fake approver");
        let asked = world.log.borrow()[0].request.command.clone().unwrap();
        assert!(!asked.is_cut());
        assert!(
            eight
                .iter()
                .all(|print| asked.as_str().contains(print.as_str()))
        );
    }

    #[test]
    fn a_question_too_long_to_show_whole_is_refused_before_asking() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let huge: Vec<String> = (0..8).map(|_| "f".repeat(400)).collect();
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let refused = PinHostKeys::new(&shelf, &Fingerprints(Ok(huge)), &world, &gate, &shelf)
            .execute("box", &PinSource::Scan, true);
        assert!(matches!(refused, Err(AppError::Invalid(_))));
        assert_eq!(world.asked.get(), 0);
        assert!(shelf.stored().host_keys.is_none());
    }

    #[test]
    fn a_fingerprint_that_cannot_be_worked_out_stops_the_pin() {
        let shelf = Shelf::with_host(Some("10.0.0.5"));
        let world = GateWorld::new(Approval::Granted);
        let gate = world.gate();
        let failed = PinHostKeys::new(&shelf, &Fingerprints(Err(())), &world, &gate, &shelf)
            .execute("box", &PinSource::Scan, false);
        assert!(matches!(failed, Err(AppError::Invalid(_))));
        assert!(shelf.stored().host_keys.is_none());
    }
}
