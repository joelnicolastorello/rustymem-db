//! Topic storage.

use rusqlite::params;
use rustymem_application::{AppError, TopicRepository, TopicSummary};
use rustymem_domain::{Description, Timestamp, TopicName};

use super::{SqliteStore, rows, storage};

const ENSURE: &str = r"
INSERT INTO topics (name, created_at, updated_at)
VALUES (?1, ?2, ?2)
ON CONFLICT (name) DO NOTHING";

const DESCRIBE: &str = r"
INSERT INTO topics (name, description, created_at, updated_at)
VALUES (?1, ?2, ?3, ?3)
ON CONFLICT (name) DO UPDATE
SET description = excluded.description,
    updated_at = excluded.updated_at";

const LIST: &str = r"
SELECT t.name,
    t.description,
    (SELECT count(*) FROM memories AS m WHERE m.topic_id = t.id AND m.archived = 0),
    (SELECT count(*) FROM credentials AS c WHERE c.topic_id = t.id)
FROM topics AS t
ORDER BY t.name";

impl TopicRepository for SqliteStore {
    fn ensure(&self, name: &TopicName, now: Timestamp) -> Result<(), AppError> {
        self.connection
            .execute(ENSURE, params![name.as_str(), now.unix_seconds()])
            .map(drop)
            .map_err(storage)
    }

    fn describe(
        &self,
        name: &TopicName,
        text: &Description,
        now: Timestamp,
    ) -> Result<(), AppError> {
        self.connection
            .execute(
                DESCRIBE,
                params![name.as_str(), text.as_str(), now.unix_seconds()],
            )
            .map(drop)
            .map_err(storage)
    }

    fn list(&self) -> Result<Vec<TopicSummary>, AppError> {
        let mut statement = self.connection.prepare_cached(LIST).map_err(storage)?;
        let topics = statement
            .query_map([], |row| {
                let name: String = row.get(0)?;
                let description: Option<String> = row.get(1)?;
                Ok((
                    name,
                    description,
                    rows::count(row, 2)?,
                    rows::count(row, 3)?,
                ))
            })
            .map_err(storage)?;
        let mut list = Vec::new();
        for topic in topics {
            let (name, description, memories, credentials) = topic.map_err(storage)?;
            list.push(TopicSummary {
                name: TopicName::new(&name)?,
                description: description.as_deref().map(Description::new).transpose()?,
                memories,
                credentials,
            });
        }
        Ok(list)
    }
}
