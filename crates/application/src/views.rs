//! Read models and raw records that cross the application boundary.

use rustymem_domain::{
    Credential, Description, IndexBudget, Memory, MemoryKind, MemoryName, Pin, ResultLimit,
    SearchText, SessionProgress, Status, TopicName,
};

/// One line of a memory listing.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemorySummary {
    pub name: MemoryName,
    pub topic: TopicName,
    pub kind: MemoryKind,
    pub description: Description,
    pub pin: Pin,
    pub status: Status,
}

/// Which memories a listing shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MemoryFilter {
    Active,
    Pinned,
    Topic(TopicName),
    Archived,
}

/// A topic with how many active memories and credentials it holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TopicSummary {
    pub name: TopicName,
    pub description: Option<Description>,
    pub memories: u32,
    pub credentials: u32,
}

/// Everything stored under one topic.
#[derive(Debug, Clone)]
pub struct TopicContents {
    pub topic: TopicSummary,
    pub memories: Vec<MemorySummary>,
    pub credentials: Vec<Credential>,
}

/// What a session starts with: pinned rules and the map of topics.
#[derive(Debug, Clone)]
pub struct SessionIndex {
    pub pinned: Vec<MemorySummary>,
    pub topics: Vec<TopicSummary>,
    pub budget: IndexBudget,
}

/// A validated search request.
#[derive(Debug, Clone)]
pub struct SearchQuery {
    pub text: SearchText,
    pub topic: Option<TopicName>,
    pub limit: ResultLimit,
}

/// Search hits, best first.
#[derive(Debug, Clone, Default)]
pub struct SearchResults {
    pub memories: Vec<MemorySummary>,
    pub credentials: Vec<Credential>,
}

/// Hook bookkeeping of one session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct SessionState {
    pub offset: u64,
    pub progress: SessionProgress,
}

/// Activity read from a transcript since an offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TranscriptDelta {
    pub tool_calls: u32,
    pub memory_writes: u32,
    pub next_offset: u64,
}

/// A memory file as read from disk, before validation.
#[derive(Debug, Clone, Default)]
pub struct RawMemory {
    pub file: String,
    pub name: Option<String>,
    pub description: Option<String>,
    pub kind: Option<String>,
    pub topic: Option<String>,
    pub pinned: bool,
    pub archived: bool,
    pub body: String,
}

/// One line of an import map: the topic of a memory and whether it is pinned.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawMapping {
    pub name: String,
    pub topic: String,
    pub pinned: bool,
}

/// What an export writes.
#[derive(Debug, Clone)]
pub struct ExportBundle {
    pub memories: Vec<Memory>,
    pub topics: Vec<TopicSummary>,
    pub credentials: Vec<Credential>,
}
