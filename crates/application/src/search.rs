//! Search over memories and credentials.

use rustymem_domain::{ResultLimit, SearchText, TopicName};

use crate::error::AppError;
use crate::ports::SearchIndex;
use crate::views::{SearchQuery, SearchResults, SearchScope};

/// A search as received from the edge.
#[derive(Debug, Clone, Default)]
pub struct SearchInput {
    pub text: String,
    pub topic: Option<String>,
    pub limit: Option<u32>,
    pub scope: SearchScope,
}

/// Finds the best memories and credentials for some words.
pub struct Search<'a> {
    index: &'a dyn SearchIndex,
}

impl<'a> Search<'a> {
    /// Wires the query.
    #[must_use]
    pub fn new(index: &'a dyn SearchIndex) -> Self {
        Self { index }
    }

    /// Validates the request and runs it.
    pub fn run(&self, input: &SearchInput) -> Result<SearchResults, AppError> {
        let query = SearchQuery {
            text: SearchText::new(&input.text)?,
            topic: input.topic.as_deref().map(TopicName::new).transpose()?,
            limit: input
                .limit
                .map(ResultLimit::new)
                .transpose()?
                .unwrap_or_default(),
            scope: input.scope,
        };
        self.index.search(&query)
    }
}
