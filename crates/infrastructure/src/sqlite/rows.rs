//! Conversion of rows into domain values, in one place.

use rusqlite::Row;
use rusqlite::types::Type;
use rustymem_application::MemorySummary;
use rustymem_domain::{
    Binding, Body, Credential, CredentialKind, CredentialName, Description, DomainError, Host,
    HostKeys, Memory, MemoryKind, MemoryName, Pin, Port, SecretState, Status, Timestamp, TopicName,
    Username,
};

/// Turns a rule violation in a stored value into a conversion error of the column.
fn checked<T>(column: usize, value: Result<T, DomainError>) -> rusqlite::Result<T> {
    value.map_err(|error| {
        rusqlite::Error::FromSqlConversionFailure(column, Type::Text, Box::new(error))
    })
}

/// Reads an optional text column through a validating constructor.
fn optional<T>(
    row: &Row<'_>,
    column: usize,
    parse: fn(&str) -> Result<T, DomainError>,
) -> rusqlite::Result<Option<T>> {
    let text: Option<String> = row.get(column)?;
    text.map(|value| checked(column, parse(&value))).transpose()
}

/// Columns: name, topic, kind, description, body, pinned, archived, `created_at`, `updated_at`.
pub(super) fn memory(row: &Row<'_>) -> rusqlite::Result<Memory> {
    Ok(Memory {
        name: checked(0, MemoryName::new(&row.get::<_, String>(0)?))?,
        topic: checked(1, TopicName::new(&row.get::<_, String>(1)?))?,
        kind: checked(2, MemoryKind::parse(&row.get::<_, String>(2)?))?,
        description: checked(3, Description::new(&row.get::<_, String>(3)?))?,
        body: checked(4, Body::new(&row.get::<_, String>(4)?))?,
        pin: Pin::from_flag(row.get(5)?),
        status: Status::from_archived(row.get(6)?),
        created: Timestamp::from_unix_seconds(row.get(7)?),
        updated: Timestamp::from_unix_seconds(row.get(8)?),
    })
}

/// Columns: `name, topic, kind, description, pinned, archived`.
pub(super) fn summary(row: &Row<'_>) -> rusqlite::Result<MemorySummary> {
    Ok(MemorySummary {
        name: checked(0, MemoryName::new(&row.get::<_, String>(0)?))?,
        topic: checked(1, TopicName::new(&row.get::<_, String>(1)?))?,
        kind: checked(2, MemoryKind::parse(&row.get::<_, String>(2)?))?,
        description: checked(3, Description::new(&row.get::<_, String>(3)?))?,
        pin: Pin::from_flag(row.get(4)?),
        status: Status::from_archived(row.get(5)?),
    })
}

/// Columns: name, topic, kind, host, port, username, note, `has_secret`, `created_at`,
/// `updated_at`, `bound`, `host_keys`.
pub(super) fn credential(row: &Row<'_>) -> rusqlite::Result<Credential> {
    let port: Option<i64> = row.get(4)?;
    let port = port
        .map(|value| {
            let number = u32::try_from(value).unwrap_or(0);
            checked(4, Port::new(number))
        })
        .transpose()?;
    let has_secret: bool = row.get(7)?;
    Ok(Credential {
        name: checked(0, CredentialName::new(&row.get::<_, String>(0)?))?,
        topic: checked(1, TopicName::new(&row.get::<_, String>(1)?))?,
        kind: checked(2, CredentialKind::parse(&row.get::<_, String>(2)?))?,
        host: optional(row, 3, Host::new)?,
        port,
        username: optional(row, 5, Username::new)?,
        note: optional(row, 6, Description::new)?,
        secret: if has_secret {
            SecretState::Stored
        } else {
            SecretState::Absent
        },
        binding: if row.get::<_, bool>(10)? {
            Binding::Bound
        } else {
            Binding::Open
        },
        host_keys: optional(row, 11, HostKeys::from_stored)?,
        created: Timestamp::from_unix_seconds(row.get(8)?),
        updated: Timestamp::from_unix_seconds(row.get(9)?),
    })
}

/// Reads a count column as `u32`.
pub(super) fn count(row: &Row<'_>, column: usize) -> rusqlite::Result<u32> {
    let value: i64 = row.get(column)?;
    u32::try_from(value).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(column, value))
}
