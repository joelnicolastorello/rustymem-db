//! JSON shapes for `--json`.

use rustymem_application::{
    AppError, FolderIndex, MemorySummary, SearchResults, SessionIndex, TopicContents, TopicSummary,
};
use rustymem_domain::{Credential, Memory, SecretState, SecretUse};
use serde::Serialize;

/// A memory summary.
#[derive(Serialize)]
pub(crate) struct SummaryView<'a> {
    name: &'a str,
    topic: &'a str,
    kind: &'a str,
    description: &'a str,
    pinned: bool,
    archived: bool,
}

/// A whole memory.
#[derive(Serialize)]
pub(crate) struct MemoryView<'a> {
    #[serde(flatten)]
    summary: SummaryView<'a>,
    body: &'a str,
    created: i64,
    updated: i64,
}

/// A credential without its secret.
#[derive(Serialize)]
pub(crate) struct CredentialView<'a> {
    name: &'a str,
    topic: &'a str,
    kind: &'a str,
    host: Option<&'a str>,
    port: Option<u16>,
    user: Option<&'a str>,
    note: Option<&'a str>,
    has_secret: bool,
    bound: bool,
}

/// One request for secrets from the log; it never holds a secret.
#[derive(Serialize)]
pub(crate) struct SecretUseView<'a> {
    at: i64,
    action: &'static str,
    credential: Option<&'a str>,
    command: Option<&'a str>,
    outcome: &'static str,
}

impl<'a> From<&'a SecretUse> for SecretUseView<'a> {
    fn from(entry: &'a SecretUse) -> Self {
        Self {
            at: entry.at.unix_seconds(),
            action: entry.request.action.as_str(),
            credential: entry
                .request
                .credential
                .as_ref()
                .map(rustymem_domain::CredentialName::as_str),
            command: entry
                .request
                .command
                .as_ref()
                .map(rustymem_domain::CommandLine::as_str),
            outcome: entry.outcome.as_str(),
        }
    }
}

/// A topic with its counts.
#[derive(Serialize)]
pub(crate) struct TopicView<'a> {
    name: &'a str,
    description: Option<&'a str>,
    memories: u32,
    credentials: u32,
}

/// Search hits.
#[derive(Serialize)]
pub(crate) struct ResultsView<'a> {
    memories: Vec<SummaryView<'a>>,
    credentials: Vec<CredentialView<'a>>,
}

/// The session index.
#[derive(Serialize)]
pub(crate) struct IndexView<'a> {
    pinned: Vec<SummaryView<'a>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    here: Option<HereView<'a>>,
    topics: Vec<TopicView<'a>>,
}

/// The names kept for the working folder.
#[derive(Serialize)]
pub(crate) struct HereView<'a> {
    topic: &'a str,
    memories: Vec<&'a str>,
    credentials: Vec<&'a str>,
}

/// One topic with its contents.
#[derive(Serialize)]
pub(crate) struct ContentsView<'a> {
    topic: TopicView<'a>,
    memories: Vec<SummaryView<'a>>,
    credentials: Vec<CredentialView<'a>>,
}

impl<'a> From<&'a MemorySummary> for SummaryView<'a> {
    fn from(memory: &'a MemorySummary) -> Self {
        Self {
            name: memory.name.as_str(),
            topic: memory.topic.as_str(),
            kind: memory.kind.as_str(),
            description: memory.description.as_str(),
            pinned: memory.pin.is_pinned(),
            archived: memory.status.is_archived(),
        }
    }
}

impl<'a> From<&'a Memory> for MemoryView<'a> {
    fn from(memory: &'a Memory) -> Self {
        Self {
            summary: SummaryView {
                name: memory.name.as_str(),
                topic: memory.topic.as_str(),
                kind: memory.kind.as_str(),
                description: memory.description.as_str(),
                pinned: memory.pin.is_pinned(),
                archived: memory.status.is_archived(),
            },
            body: memory.body.as_str(),
            created: memory.created.unix_seconds(),
            updated: memory.updated.unix_seconds(),
        }
    }
}

impl<'a> From<&'a Credential> for CredentialView<'a> {
    fn from(credential: &'a Credential) -> Self {
        Self {
            name: credential.name.as_str(),
            topic: credential.topic.as_str(),
            kind: credential.kind.as_str(),
            host: credential.host.as_ref().map(rustymem_domain::Host::as_str),
            port: credential.port.map(rustymem_domain::Port::get),
            user: credential
                .username
                .as_ref()
                .map(rustymem_domain::Username::as_str),
            note: credential
                .note
                .as_ref()
                .map(rustymem_domain::Description::as_str),
            has_secret: credential.secret == SecretState::Stored,
            bound: credential.binding == rustymem_domain::Binding::Bound,
        }
    }
}

impl<'a> From<&'a TopicSummary> for TopicView<'a> {
    fn from(topic: &'a TopicSummary) -> Self {
        Self {
            name: topic.name.as_str(),
            description: topic
                .description
                .as_ref()
                .map(rustymem_domain::Description::as_str),
            memories: topic.memories,
            credentials: topic.credentials,
        }
    }
}

impl<'a> From<&'a SearchResults> for ResultsView<'a> {
    fn from(results: &'a SearchResults) -> Self {
        Self {
            memories: results.memories.iter().map(SummaryView::from).collect(),
            credentials: results
                .credentials
                .iter()
                .map(CredentialView::from)
                .collect(),
        }
    }
}

impl<'a> From<&'a SessionIndex> for IndexView<'a> {
    fn from(index: &'a SessionIndex) -> Self {
        Self {
            pinned: index.pinned.iter().map(SummaryView::from).collect(),
            here: index.here.as_ref().map(HereView::from),
            topics: index.topics.iter().map(TopicView::from).collect(),
        }
    }
}

impl<'a> From<&'a FolderIndex> for HereView<'a> {
    fn from(folder: &'a FolderIndex) -> Self {
        Self {
            topic: folder.topic.as_str(),
            memories: folder
                .memories
                .iter()
                .map(rustymem_domain::MemoryName::as_str)
                .collect(),
            credentials: folder
                .credentials
                .iter()
                .map(rustymem_domain::CredentialName::as_str)
                .collect(),
        }
    }
}

impl<'a> From<&'a TopicContents> for ContentsView<'a> {
    fn from(contents: &'a TopicContents) -> Self {
        Self {
            topic: TopicView::from(&contents.topic),
            memories: contents.memories.iter().map(SummaryView::from).collect(),
            credentials: contents
                .credentials
                .iter()
                .map(CredentialView::from)
                .collect(),
        }
    }
}

/// Serializes a view as one line of JSON.
pub(crate) fn json<T: Serialize>(view: &T) -> Result<String, AppError> {
    serde_json::to_string(view)
        .map(|text| text + "\n")
        .map_err(|error| AppError::Files {
            detail: format!("JSON output: {error}"),
        })
}
