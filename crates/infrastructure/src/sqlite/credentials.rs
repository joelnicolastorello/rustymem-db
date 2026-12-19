//! Credential metadata storage.

use rusqlite::{OptionalExtension, params};
use rustymem_application::{AppError, CredentialRepository, Entity};
use rustymem_domain::{Binding, Credential, CredentialName, HostKeys, SecretState, TopicName};

use super::{SqliteStore, rows, storage};

const FIND: &str = r"
SELECT name, topic, kind, host, port, username, note, has_secret, created_at, updated_at, bound,
    host_keys
FROM credential_rows
WHERE name = ?1";

const UPSERT: &str = r"
INSERT INTO credentials
    (name, topic_id, kind, host, port, username, note, has_secret, created_at, updated_at, bound,
        host_keys)
VALUES (?1, (SELECT id FROM topics WHERE name = ?2), ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
ON CONFLICT (name) DO UPDATE
SET topic_id = excluded.topic_id,
    kind = excluded.kind,
    host = excluded.host,
    port = excluded.port,
    username = excluded.username,
    note = excluded.note,
    has_secret = excluded.has_secret,
    updated_at = excluded.updated_at,
    bound = excluded.bound,
    host_keys = excluded.host_keys";

const DELETE: &str = "DELETE FROM credentials WHERE name = ?1";

const ALL: &str = r"
SELECT name, topic, kind, host, port, username, note, has_secret, created_at, updated_at, bound,
    host_keys
FROM credential_rows
ORDER BY name";

const BY_TOPIC: &str = r"
SELECT name, topic, kind, host, port, username, note, has_secret, created_at, updated_at, bound,
    host_keys
FROM credential_rows
WHERE topic = ?1
ORDER BY name";

impl CredentialRepository for SqliteStore {
    fn find(&self, name: &CredentialName) -> Result<Option<Credential>, AppError> {
        self.connection
            .query_row(FIND, [name.as_str()], rows::credential)
            .optional()
            .map_err(storage)
    }

    fn upsert(&self, credential: &Credential) -> Result<(), AppError> {
        self.connection
            .execute(
                UPSERT,
                params![
                    credential.name.as_str(),
                    credential.topic.as_str(),
                    credential.kind.as_str(),
                    credential.host.as_ref().map(rustymem_domain::Host::as_str),
                    credential.port.map(|port| i64::from(port.get())),
                    credential
                        .username
                        .as_ref()
                        .map(rustymem_domain::Username::as_str),
                    credential
                        .note
                        .as_ref()
                        .map(rustymem_domain::Description::as_str),
                    credential.secret == SecretState::Stored,
                    credential.created.unix_seconds(),
                    credential.updated.unix_seconds(),
                    credential.binding == Binding::Bound,
                    credential.host_keys.as_ref().map(HostKeys::as_text),
                ],
            )
            .map(drop)
            .map_err(storage)
    }

    fn delete(&self, name: &CredentialName) -> Result<(), AppError> {
        let changed = self
            .connection
            .execute(DELETE, [name.as_str()])
            .map_err(storage)?;
        if changed == 0 {
            return Err(AppError::NotFound {
                entity: Entity::Credential,
                name: name.as_str().to_owned(),
            });
        }
        Ok(())
    }

    fn list(&self, topic: Option<&TopicName>) -> Result<Vec<Credential>, AppError> {
        let (sql, values): (&str, Vec<&str>) = match topic {
            Some(topic) => (BY_TOPIC, vec![topic.as_str()]),
            None => (ALL, Vec::new()),
        };
        let mut statement = self.connection.prepare_cached(sql).map_err(storage)?;
        let rows = statement
            .query_map(rusqlite::params_from_iter(values), rows::credential)
            .map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }
}
