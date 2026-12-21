//! Texts about a request's headers and about daily backups that are not valid copies.

/// A header that repeats the one that carries the secret.
pub(crate) const HEADER_REPEATED: &str = "a header repeats the one that carries the secret, or frames the message (Content-Length, Host...)";

/// A file under a daily backup's name that is not a valid copy of the database.
pub(crate) fn backup_invalid(name: &str) -> String {
    format!(
        "the daily backup {name} is not a valid database (cut or damaged); it was kept and no backup was made today, nothing was deleted; move it away so the next session start can write a new copy"
    )
}

#[cfg(test)]
mod tests {
    use rustymem_application::{AppError, Refusal};
    use rustymem_domain::{DomainError, Field, Reason};

    use crate::messages;

    #[test]
    fn the_texts_about_bound_credentials_name_both_connectors() {
        let texts = [
            messages::BINDING_BOUND.to_owned(),
            messages::not_approved(Refusal::Bound).to_owned(),
            messages::not_approved(Refusal::Unbound).to_owned(),
        ];
        for text in texts {
            assert!(text.contains("rustymem ssh"), "{text}");
            assert!(text.contains("rustymem http"), "{text}");
        }
    }

    #[test]
    fn a_damaged_backup_and_a_repeated_header_have_their_own_texts() {
        let backup = messages::error(&AppError::BackupInvalid {
            name: "memory-2026-12-16.db".to_owned(),
        });
        assert!(backup.contains("memory-2026-12-16.db") && backup.contains("kept"));
        let header =
            messages::domain_error(&DomainError::new(Field::HttpRequest, Reason::Duplicate));
        assert!(header.contains("repeats the one that carries the secret"));
        assert_eq!(
            messages::exit_code(&AppError::BackupInvalid {
                name: String::new()
            }),
            1
        );
    }
}
