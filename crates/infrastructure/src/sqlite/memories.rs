//! Memory storage.

use rusqlite::{OptionalExtension, ToSql, params};
use rustymem_application::{AppError, Entity, MemoryFilter, MemoryRepository, MemorySummary};
use rustymem_domain::{Memory, MemoryName};

use super::{SqliteStore, is_unique_violation, rows, storage};

const FIND: &str = r"
SELECT name, topic, kind, description, body, pinned, archived, created_at, updated_at
FROM memory_rows
WHERE name = ?1";

const ALL: &str = r"
SELECT name, topic, kind, description, body, pinned, archived, created_at, updated_at
FROM memory_rows
ORDER BY topic, name";

const INSERT: &str = r"
INSERT INTO memories
    (name, topic_id, kind, description, body, pinned, archived, created_at, updated_at)
VALUES (?1, (SELECT id FROM topics WHERE name = ?2), ?3, ?4, ?5, ?6, ?7, ?8, ?9)";

const UPDATE: &str = r"
UPDATE memories
SET topic_id = (SELECT id FROM topics WHERE name = ?2),
    kind = ?3,
    description = ?4,
    body = ?5,
    pinned = ?6,
    archived = ?7,
    updated_at = ?8
WHERE name = ?1";

const PURGE: &str = "DELETE FROM memories WHERE name = ?1";

const ACTIVE: &str = r"
SELECT name, topic, kind, description, pinned, archived
FROM memory_rows
WHERE archived = 0
ORDER BY topic, name";

const PINNED: &str = r"
SELECT name, topic, kind, description, pinned, archived
FROM memory_rows
WHERE pinned = 1 AND archived = 0
ORDER BY topic, name";

const BY_TOPIC: &str = r"
SELECT name, topic, kind, description, pinned, archived
FROM memory_rows
WHERE topic = ?1 AND archived = 0
ORDER BY name";

const ARCHIVED: &str = r"
SELECT name, topic, kind, description, pinned, archived
FROM memory_rows
WHERE archived = 1
ORDER BY topic, name";

impl SqliteStore {
    // Runs a summary query with its parameters.
    fn summaries_with(
        &self,
        sql: &str,
        values: &[&dyn ToSql],
    ) -> Result<Vec<MemorySummary>, AppError> {
        let mut statement = self.connection.prepare_cached(sql).map_err(storage)?;
        let rows = statement
            .query_map(values, rows::summary)
            .map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }

    // Fails with `NotFound` when a write touched no row.
    fn expect_one(changed: usize, name: &MemoryName) -> Result<(), AppError> {
        if changed == 0 {
            return Err(AppError::NotFound {
                entity: Entity::Memory,
                name: name.as_str().to_owned(),
            });
        }
        Ok(())
    }
}

impl MemoryRepository for SqliteStore {
    fn find(&self, name: &MemoryName) -> Result<Option<Memory>, AppError> {
        self.connection
            .query_row(FIND, [name.as_str()], rows::memory)
            .optional()
            .map_err(storage)
    }

    fn insert(&self, memory: &Memory) -> Result<(), AppError> {
        self.connection
            .execute(
                INSERT,
                params![
                    memory.name.as_str(),
                    memory.topic.as_str(),
                    memory.kind.as_str(),
                    memory.description.as_str(),
                    memory.body.as_str(),
                    memory.pin.is_pinned(),
                    memory.status.is_archived(),
                    memory.created.unix_seconds(),
                    memory.updated.unix_seconds(),
                ],
            )
            .map(drop)
            .map_err(|error| {
                if is_unique_violation(&error) {
                    AppError::AlreadyExists {
                        entity: Entity::Memory,
                        name: memory.name.as_str().to_owned(),
                    }
                } else {
                    storage(error)
                }
            })
    }

    fn update(&self, memory: &Memory) -> Result<(), AppError> {
        let changed = self
            .connection
            .execute(
                UPDATE,
                params![
                    memory.name.as_str(),
                    memory.topic.as_str(),
                    memory.kind.as_str(),
                    memory.description.as_str(),
                    memory.body.as_str(),
                    memory.pin.is_pinned(),
                    memory.status.is_archived(),
                    memory.updated.unix_seconds(),
                ],
            )
            .map_err(storage)?;
        Self::expect_one(changed, &memory.name)
    }

    fn purge(&self, name: &MemoryName) -> Result<(), AppError> {
        let changed = self
            .connection
            .execute(PURGE, [name.as_str()])
            .map_err(storage)?;
        Self::expect_one(changed, name)
    }

    fn summaries(&self, filter: &MemoryFilter) -> Result<Vec<MemorySummary>, AppError> {
        match filter {
            MemoryFilter::Active => self.summaries_with(ACTIVE, &[]),
            MemoryFilter::Pinned => self.summaries_with(PINNED, &[]),
            MemoryFilter::Archived => self.summaries_with(ARCHIVED, &[]),
            MemoryFilter::Topic(topic) => self.summaries_with(BY_TOPIC, &[&topic.as_str()]),
        }
    }

    fn all(&self) -> Result<Vec<Memory>, AppError> {
        let mut statement = self.connection.prepare(ALL).map_err(storage)?;
        let rows = statement.query_map([], rows::memory).map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }
}
