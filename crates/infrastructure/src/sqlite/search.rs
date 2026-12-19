//! Full-text search with FTS5: every word must match, and if nothing does, any word may.

use rusqlite::params;
use rustymem_application::{AppError, SearchIndex, SearchQuery, SearchResults};

use super::{SqliteStore, rows, storage};

const MEMORIES: &str = r"
SELECT r.name, r.topic, r.kind, r.description, r.pinned, r.archived
FROM memory_search
JOIN memory_rows AS r ON r.id = memory_search.rowid
WHERE memory_search MATCH ?1
    AND r.archived = 0
    AND (?2 IS NULL OR r.topic = ?2)
ORDER BY bm25(memory_search, 10.0, 4.0, 1.0)
LIMIT ?3";

const CREDENTIALS: &str = r"
SELECT r.name, r.topic, r.kind, r.host, r.port, r.username, r.note, r.has_secret,
    r.created_at, r.updated_at, r.bound, r.host_keys
FROM credential_search
JOIN credential_rows AS r ON r.id = credential_search.rowid
WHERE credential_search MATCH ?1
    AND (?2 IS NULL OR r.topic = ?2)
ORDER BY bm25(credential_search, 10.0, 4.0, 2.0, 1.0)
LIMIT ?3";

/// Builds an FTS5 expression of quoted prefix terms, so user text is never parsed as syntax.
fn match_expression(terms: &[String], joiner: &str) -> Option<String> {
    let quoted: Vec<String> = terms
        .iter()
        .filter(|term| term.chars().any(char::is_alphanumeric))
        .map(|term| format!("\"{}\"*", term.replace('"', "\"\"")))
        .collect();
    if quoted.is_empty() {
        None
    } else {
        Some(quoted.join(joiner))
    }
}

impl SqliteStore {
    // Runs both searches with one expression.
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
    fn search(&self, query: &SearchQuery) -> Result<SearchResults, AppError> {
        let terms = query.text.terms();
        let Some(all_words) = match_expression(terms, " AND ") else {
            return Ok(SearchResults::default());
        };
        let results = self.search_with(&all_words, query)?;
        let nothing = results.memories.is_empty() && results.credentials.is_empty();
        match match_expression(terms, " OR ") {
            Some(any_word) if nothing && terms.len() > 1 => self.search_with(&any_word, query),
            _ => Ok(results),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::match_expression;

    #[test]
    fn quotes_terms_and_drops_punctuation_only_words() {
        let terms = ["ssh".to_owned(), "a\"b".to_owned(), "--".to_owned()];
        assert_eq!(
            match_expression(&terms, " AND ").unwrap(),
            "\"ssh\"* AND \"a\"\"b\"*"
        );
        assert_eq!(match_expression(&["--".to_owned()], " AND "), None);
    }
}
