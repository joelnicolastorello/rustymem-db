//! Full-text search with FTS5: every word must match, and if nothing does, any word may. Memories
//! that match the words as typed come first; those that match only other forms of the words
//! (their stems, decision 0030) follow.

use rusqlite::params;
use rustymem_application::{
    AppError, MemorySummary, SearchIndex, SearchQuery, SearchResults, SearchScope,
};

use super::{SqliteStore, rows, storage};
use crate::stemmer::{fold, stem_word, words};

const MEMORIES: &str = r"
SELECT r.name, r.topic, r.kind, r.description, r.pinned, r.archived
FROM memory_search
JOIN memory_rows AS r ON r.id = memory_search.rowid
WHERE memory_search MATCH ?1
    AND r.archived = 0
    AND (?2 IS NULL OR r.topic = ?2)
ORDER BY bm25(memory_search, 10.0, 4.0, 1.0), r.name
LIMIT ?3";

const STEMMED_MEMORIES: &str = r"
SELECT r.name, r.topic, r.kind, r.description, r.pinned, r.archived
FROM memory_stems
JOIN memory_rows AS r ON r.id = memory_stems.rowid
WHERE memory_stems MATCH ?1
    AND r.archived = 0
    AND (?2 IS NULL OR r.topic = ?2)
ORDER BY bm25(memory_stems, 10.0, 4.0, 1.0), r.name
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

/// The stems of the terms' words as FTS5 terms: a cut stem must match whole, so `venta` never
/// finds `ventana`; a word left as it was keeps matching as a prefix, like the typed terms.
fn stemmed_terms(terms: &[String]) -> Vec<String> {
    terms
        .iter()
        .flat_map(|term| words(term))
        .map(|word| {
            let stem = stem_word(word).replace('"', "");
            if stem == fold(word) {
                format!("\"{stem}\"*")
            } else {
                format!("\"{stem}\"")
            }
        })
        .collect()
}

/// One search: the expression for the words as typed and the one for their stems.
struct Expressions {
    typed: String,
    stemmed: String,
}

impl SqliteStore {
    // The memories that match one expression in one index.
    fn memories(
        &self,
        sql: &str,
        expression: &str,
        query: &SearchQuery,
    ) -> Result<Vec<MemorySummary>, AppError> {
        let topic = query.topic.as_ref().map(rustymem_domain::TopicName::as_str);
        let limit = i64::from(query.limit.get());
        let mut statement = self.connection.prepare_cached(sql).map_err(storage)?;
        statement
            .query_map(params![expression, topic, limit], rows::summary)
            .map_err(storage)?
            .collect::<Result<_, _>>()
            .map_err(storage)
    }

    // Typed matches first, then stem matches not already listed, up to the limit.
    fn ranked_memories(
        &self,
        expressions: &Expressions,
        query: &SearchQuery,
    ) -> Result<Vec<MemorySummary>, AppError> {
        let mut memories = self.memories(MEMORIES, &expressions.typed, query)?;
        let limit = usize::try_from(query.limit.get()).unwrap_or(usize::MAX);
        if memories.len() >= limit || expressions.stemmed.is_empty() {
            return Ok(memories);
        }
        for found in self.memories(STEMMED_MEMORIES, &expressions.stemmed, query)? {
            if memories.len() >= limit {
                break;
            }
            if !memories.iter().any(|listed| listed.name == found.name) {
                memories.push(found);
            }
        }
        Ok(memories)
    }

    // Runs the searches of the scope with one pair of expressions.
    fn search_with(
        &self,
        expressions: &Expressions,
        query: &SearchQuery,
    ) -> Result<SearchResults, AppError> {
        let topic = query.topic.as_ref().map(rustymem_domain::TopicName::as_str);
        let limit = i64::from(query.limit.get());
        let expression = expressions.typed.as_str();
        let memories = self.ranked_memories(expressions, query)?;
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
        let stemmed = stemmed_terms(query.text.terms());
        let joined = |operator: &str| Expressions {
            typed: quoted.join(operator),
            stemmed: stemmed.join(operator),
        };
        let results = self.search_with(&joined(" AND "), query)?;
        let nothing = results.memories.is_empty() && results.credentials.is_empty();
        if nothing && quoted.len() > 1 {
            return self.search_with(&joined(" OR "), query);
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

    // Memories with the given names and bodies, in the topic `work`.
    fn with_bodies(pairs: &[(&str, &str)]) -> SqliteStore {
        let store = SqliteStore::open_in_memory().unwrap();
        let topic = TopicName::new("work").unwrap();
        let at = Timestamp::from_unix_seconds(1);
        store.ensure(&topic, at).unwrap();
        for (name, body) in pairs {
            store
                .insert(&Memory {
                    name: MemoryName::new(name).unwrap(),
                    topic: topic.clone(),
                    kind: MemoryKind::Project,
                    description: Description::new("Notes").unwrap(),
                    body: Body::new(body).unwrap(),
                    pin: Pin::Normal,
                    status: Status::Active,
                    created: at,
                    updated: at,
                })
                .unwrap();
        }
        store
    }

    // The names of the memories found, in order.
    fn names(store: &SqliteStore, text: &str) -> Vec<String> {
        store
            .search(&query(text, 5, SearchScope::MemoriesOnly))
            .unwrap()
            .memories
            .into_iter()
            .map(|summary| summary.name.as_str().to_owned())
            .collect()
    }

    #[test]
    fn other_forms_of_a_word_match_after_the_word_as_typed() {
        let store = with_bodies(&[
            ("a-derived", "Se despliega los lunes"),
            ("b-exact", "El despliegue del lunes"),
            ("c-infinitive", "Para desplegar hace falta acceso"),
            ("d-window", "La ventana del servidor"),
        ]);
        assert_eq!(
            names(&store, "despliegue"),
            ["b-exact", "a-derived", "c-infinitive"]
        );
        assert_eq!(
            names(&store, "despliega"),
            ["a-derived", "b-exact", "c-infinitive"]
        );
        // `ventas` cuts to `vent`, which must match whole: `ventana` is not found.
        assert_eq!(names(&store, "ventas"), [] as [String; 0]);
        assert_eq!(names(&store, "desplegar acceso"), ["c-infinitive"]);
    }

    #[test]
    fn stems_follow_edits_and_removals() {
        let store = with_bodies(&[("note", "Se despliega los lunes")]);
        store
            .connection
            .execute("UPDATE memories SET body = 'nada que ver'", [])
            .unwrap();
        assert_eq!(names(&store, "despliegue"), [] as [String; 0]);
        assert_eq!(names(&store, "nada"), ["note"]);
        store
            .connection
            .execute("DELETE FROM memories", [])
            .unwrap();
        let left: i64 = store
            .connection
            .query_row("SELECT count(*) FROM memory_stems", [], |row| row.get(0))
            .unwrap();
        assert_eq!(left, 0);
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

    #[test]
    fn cut_stems_match_whole_and_uncut_words_as_prefixes() {
        let terms = [
            "Despliegue".to_owned(),
            "ssh-key".to_owned(),
            "--".to_owned(),
        ];
        assert_eq!(
            stemmed_terms(&terms).join(" AND "),
            "\"despleg\" AND \"ssh\"* AND \"key\"*"
        );
    }
}
