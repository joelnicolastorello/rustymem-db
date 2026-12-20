//! Full-text search with FTS5: every word must match, and if nothing does, any word may.

use rusqlite::params;
use rustymem_application::{AppError, SearchIndex, SearchQuery, SearchResults, SearchScope};

use super::{SqliteStore, rows, storage};

const MEMORIES: &str = r"
SELECT r.name, r.topic, r.kind, r.description, r.pinned, r.archived
FROM memory_search
JOIN memory_rows AS r ON r.id = memory_search.rowid
WHERE memory_search MATCH ?1
    AND r.archived = 0
    AND (?2 IS NULL OR r.topic = ?2)
ORDER BY bm25(memory_search, 10.0, 4.0, 1.0), r.name
LIMIT ?3";

const CREDENTIALS: &str = r"
SELECT r.name, r.topic, r.kind, r.host, r.port, r.username, r.note, r.has_secret,
    r.created_at, r.updated_at, r.bound, r.host_keys
FROM credential_search
JOIN credential_rows AS r ON r.id = credential_search.rowid
WHERE credential_search MATCH ?1
    AND (?2 IS NULL OR r.topic = ?2)
ORDER BY bm25(credential_search, 10.0, 4.0, 2.0, 1.0), r.name
LIMIT ?3";

/// The terms that can match: those with a letter or digit, quoted as FTS5 prefix terms so user
/// text is never parsed as syntax.
fn quoted_terms(terms: &[String]) -> Vec<String> {
    terms
        .iter()
        .filter(|term| term.chars().any(char::is_alphanumeric))
        .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
        .collect()
}

impl SqliteStore {
    // Runs the searches of the scope with one expression.
    fn search_with(
        &self,
        expression: &str,
        query: &SearchQuery,
    ) -> Result<SearchResults, AppError> {
        let topic = query.topic.as_ref().map(rustymem_domain::TopicName::as_str);
        let limit = i64::from(query.limit.get());
        let mut statement = self.connection.prepare_cached(MEMORIES).map_err(storage)?;
        let memories = statement
            .query_map(params![expression, topic, limit], rows::summary)
            .map_err(storage)?
            .collect::<Result<_, _>>()
            .map_err(storage)?;
        if query.scope == SearchScope::MemoriesOnly {
            return Ok(SearchResults {
                memories,
                credentials: Vec::new(),
            });
        }
        let mut statement = self
            .connection
            .prepare_cached(CREDENTIALS)
            .map_err(storage)?;
        let credentials = statement
            .query_map(params![expression, topic, limit], rows::credential)
            .map_err(storage)?
            .collect::<Result<_, _>>()
            .map_err(storage)?;
        Ok(SearchResults {
            memories,
            credentials,
        })
    }
}

impl SearchIndex for SqliteStore {
    // Every useful word first; only when that finds nothing and there are two or more useful
    // words, any of them. Ties in rank are ordered by name.
    fn search(&self, query: &SearchQuery) -> Result<SearchResults, AppError> {
        let quoted = quoted_terms(query.text.terms());
        if quoted.is_empty() {
            return Ok(SearchResults::default());
        }
        let results = self.search_with(&quoted.join(" AND "), query)?;
        let nothing = results.memories.is_empty() && results.credentials.is_empty();
        if nothing && quoted.len() > 1 {
            return self.search_with(&quoted.join(" OR "), query);
        }
        Ok(results)
    }
}

#[cfg(test)]
mod tests {
    use rustymem_application::{CredentialRepository, MemoryRepository, TopicRepository};
    use rustymem_domain::{
        Binding, Body, Credential, CredentialKind, CredentialName, Description, Memory, MemoryKind,
        MemoryName, Pin, ResultLimit, SearchText, SecretState, Status, Timestamp, TopicName,
    };

    use super::*;

    // A memory that says «café» and a credential whose note says «café azul».
    fn mixed() -> SqliteStore {
        let store = SqliteStore::open_in_memory().unwrap();
        let topic = TopicName::new("work").unwrap();
        let at = Timestamp::from_unix_seconds(1);
        store.ensure(&topic, at).unwrap();
        for name in ["cafe-notes", "cafe-plan"] {
            store
                .insert(&Memory {
                    name: MemoryName::new(name).unwrap(),
                    topic: topic.clone(),
                    kind: MemoryKind::Project,
                    description: Description::new("Where the café is").unwrap(),
                    body: Body::new("café").unwrap(),
                    pin: Pin::Normal,
                    status: Status::Active,
                    created: at,
                    updated: at,
                })
                .unwrap();
        }
        store
            .upsert(&Credential {
                name: CredentialName::new("cafe-wifi").unwrap(),
                topic,
                kind: CredentialKind::Other,
                host: None,
                port: None,
                username: None,
                note: Some(Description::new("café azul").unwrap()),
                secret: SecretState::Absent,
                binding: Binding::Open,
                host_keys: None,
                created: at,
                updated: at,
            })
            .unwrap();
        store
    }

    fn query(text: &str, limit: u32, scope: SearchScope) -> SearchQuery {
        SearchQuery {
            text: SearchText::new(text).unwrap(),
            topic: None,
            limit: ResultLimit::new(limit).unwrap(),
            scope,
        }
    }

    #[test]
    fn memories_only_decide_their_own_fallback_to_any_word() {
        let store = mixed();
        let everything = store
            .search(&query("café azul", 5, SearchScope::Everything))
            .unwrap();
        assert_eq!(
            (everything.memories.len(), everything.credentials.len()),
            (0, 1)
        );
        let memories = store
            .search(&query("café azul", 5, SearchScope::MemoriesOnly))
            .unwrap();
        assert_eq!(
            (memories.memories.len(), memories.credentials.len()),
            (2, 0)
        );
    }

    #[test]
    fn the_limit_applies_to_memories_and_credentials_apart() {
        let results = mixed()
            .search(&query("ca", 1, SearchScope::Everything))
            .unwrap();
        assert_eq!((results.memories.len(), results.credentials.len()), (1, 1));
        // Two memories with the same rank: the cut keeps the first by name, every time.
        assert_eq!(results.memories[0].name.as_str(), "cafe-notes");
    }

    #[test]
    fn one_useful_word_is_not_searched_again_with_or() {
        let results = mixed()
            .search(&query("zzz --", 5, SearchScope::Everything))
            .unwrap();
        assert!(results.memories.is_empty() && results.credentials.is_empty());
        assert_eq!(quoted_terms(&["zzz".to_owned(), "--".to_owned()]).len(), 1);
    }

    #[test]
    fn quotes_terms_and_drops_punctuation_only_words() {
        let terms = ["ssh".to_owned(), "a\"b".to_owned(), "--".to_owned()];
        assert_eq!(
            quoted_terms(&terms).join(" AND "),
            "\"ssh\"* AND \"a\"\"b\"*"
        );
        assert_eq!(quoted_terms(&["--".to_owned()]), [] as [String; 0]);
    }
}
