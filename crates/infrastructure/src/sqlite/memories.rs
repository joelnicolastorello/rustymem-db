//! Memory storage.

use rusqlite::{OptionalExtension, ToSql, params};
use rustymem_application::{AppError, Entity, MemoryFilter, MemoryRepository, MemorySummary};
use rustymem_domain::{Memory, MemoryName, Timestamp};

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

const RECENT_IN_TOPIC: &str = r"
SELECT name, topic, kind, description, pinned, archived
FROM memory_rows
WHERE topic = ?1 AND archived = 0
ORDER BY updated_at DESC, name";

const UNUSED: &str = r"
SELECT m.name, t.name, m.kind, m.description, m.pinned, m.archived
FROM memories AS m
JOIN topics AS t ON t.id = m.topic_id
WHERE m.archived = 0 AND m.pinned = 0 AND coalesce(m.last_read_at, m.updated_at) < ?1
ORDER BY coalesce(m.last_read_at, m.updated_at), m.name";

const LONGER_THAN: &str = r"
SELECT name, length(CAST(body AS BLOB))
FROM memories
WHERE archived = 0 AND length(CAST(body AS BLOB)) > ?1
ORDER BY 2 DESC, name";

const RECORD_READ: &str = r"
UPDATE memories
SET read_count = read_count + 1, last_read_at = ?2
WHERE name = ?1";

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
            MemoryFilter::RecentInTopic(topic) => {
                self.summaries_with(RECENT_IN_TOPIC, &[&topic.as_str()])
            }
            MemoryFilter::Unused { before } => {
                self.summaries_with(UNUSED, &[&before.unix_seconds()])
            }
        }
    }

    fn record_reads(&self, names: &[MemoryName], at: Timestamp) -> Result<usize, AppError> {
        let mut statement = self
            .connection
            .prepare_cached(RECORD_READ)
            .map_err(storage)?;
        let mut counted = 0;
        for name in names {
            counted += statement
                .execute(params![name.as_str(), at.unix_seconds()])
                .map_err(storage)?;
        }
        Ok(counted)
    }

    fn longer_than(&self, bytes: usize) -> Result<Vec<(MemoryName, usize)>, AppError> {
        let limit = i64::try_from(bytes).unwrap_or(i64::MAX);
        let mut statement = self.connection.prepare(LONGER_THAN).map_err(storage)?;
        let rows = statement
            .query_map([limit], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
            })
            .map_err(storage)?;
        rows.map(|row| {
            let (name, length) = row.map_err(storage)?;
            let name = MemoryName::new(&name).map_err(|_| super::corrupt("memory name"))?;
            Ok((name, usize::try_from(length).unwrap_or(usize::MAX)))
        })
        .collect()
    }

    fn all(&self) -> Result<Vec<Memory>, AppError> {
        let mut statement = self.connection.prepare(ALL).map_err(storage)?;
        let rows = statement.query_map([], rows::memory).map_err(storage)?;
        rows.collect::<Result<_, _>>().map_err(storage)
    }
}

#[cfg(test)]
mod tests {
    use rustymem_application::TopicRepository;
    use rustymem_domain::{Body, Description, MemoryKind, Pin, Status, TopicName};

    use super::*;

    const DAY: i64 = 86_400;

    fn memory(name: &str, pin: Pin, updated_days: i64) -> Memory {
        Memory {
            name: MemoryName::new(name).unwrap(),
            topic: TopicName::new("work").unwrap(),
            kind: MemoryKind::Reference,
            description: Description::new("A note").unwrap(),
            body: Body::new("Body.").unwrap(),
            pin,
            status: Status::Active,
            created: Timestamp::from_unix_seconds(0),
            updated: Timestamp::from_unix_seconds(updated_days * DAY),
        }
    }

    fn store_with(memories: &[Memory]) -> SqliteStore {
        let store = SqliteStore::open_in_memory().unwrap();
        store
            .ensure(
                &TopicName::new("work").unwrap(),
                Timestamp::from_unix_seconds(0),
            )
            .unwrap();
        for memory in memories {
            store.insert(memory).unwrap();
        }
        store
    }

    fn names(summaries: &[MemorySummary]) -> Vec<&str> {
        summaries
            .iter()
            .map(|summary| summary.name.as_str())
            .collect()
    }

    #[test]
    fn long_memories_are_measured_in_bytes_and_only_when_active() {
        let mut wide = memory("wide", Pin::Normal, 1);
        wide.body = Body::new(&"\u{e9}".repeat(6)).unwrap();
        let mut asleep = memory("asleep", Pin::Normal, 1);
        asleep.body = Body::new(&"x".repeat(20)).unwrap();
        asleep.status = Status::Archived;
        let store = store_with(&[wide, asleep, memory("short", Pin::Normal, 1)]);
        let long = store.longer_than(10).unwrap();
        assert_eq!(long, [(MemoryName::new("wide").unwrap(), 12)]);
        let missing = [MemoryName::new("ghost").unwrap()];
        assert_eq!(
            store
                .record_reads(&missing, Timestamp::from_unix_seconds(1))
                .unwrap(),
            0
        );
    }

    #[test]
    fn reads_are_counted_and_unused_looks_at_the_last_read_or_update() {
        let store = store_with(&[
            memory("old", Pin::Normal, 10),
            memory("older", Pin::Normal, 5),
            memory("read-lately", Pin::Normal, 1),
            memory("rule", Pin::Pinned, 1),
        ]);
        let read = [MemoryName::new("read-lately").unwrap()];
        store
            .record_reads(&read, Timestamp::from_unix_seconds(100 * DAY))
            .unwrap();
        store
            .record_reads(&read, Timestamp::from_unix_seconds(101 * DAY))
            .unwrap();
        let count: i64 = store
            .connection
            .query_row(
                "SELECT read_count FROM memories WHERE name = 'read-lately'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(count, 2);
        let before = Timestamp::from_unix_seconds(50 * DAY);
        let unused = store.summaries(&MemoryFilter::Unused { before }).unwrap();
        assert_eq!(names(&unused), ["older", "old"]);
        let before = Timestamp::from_unix_seconds(150 * DAY);
        let unused = store.summaries(&MemoryFilter::Unused { before }).unwrap();
        assert_eq!(names(&unused), ["older", "old", "read-lately"]);
    }

    #[test]
    fn an_update_after_the_last_read_does_not_count_as_use() {
        let store = store_with(&[memory("edited", Pin::Normal, 100)]);
        let name = [MemoryName::new("edited").unwrap()];
        store
            .record_reads(&name, Timestamp::from_unix_seconds(2 * DAY))
            .unwrap();
        let before = Timestamp::from_unix_seconds(50 * DAY);
        let unused = store.summaries(&MemoryFilter::Unused { before }).unwrap();
        assert_eq!(
            names(&unused),
            ["edited"],
            "decision 0012: the last read decides"
        );
    }

    #[test]
    fn recent_in_topic_puts_the_latest_update_first() {
        let store = store_with(&[
            memory("a-old", Pin::Normal, 1),
            memory("b-new", Pin::Normal, 9),
            memory("c-mid", Pin::Pinned, 5),
        ]);
        let topic = TopicName::new("work").unwrap();
        let recent = store
            .summaries(&MemoryFilter::RecentInTopic(topic))
            .unwrap();
        assert_eq!(names(&recent), ["b-new", "c-mid", "a-old"]);
    }
}
