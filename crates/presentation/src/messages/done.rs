//! Confirmations of writes: one text per kind of change.

/// What a write did, for its confirmation line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Done {
    MemorySaved,
    MemoryUpdated,
    MemoryAppended,
    MemoryArchived,
    MemoryPurged,
    MemoryRestored,
    TopicSaved,
    CredentialSaved,
    CredentialRemoved,
    SettingSaved,
}

/// The confirmation of a write, `<what>: <name>`.
pub(crate) fn saved(what: Done, name: &str) -> String {
    let what = match what {
        Done::MemorySaved => "saved",
        Done::MemoryUpdated => "updated",
        Done::MemoryAppended => "appended",
        Done::MemoryArchived => "archived",
        Done::MemoryPurged => "purged",
        Done::MemoryRestored => "restored",
        Done::TopicSaved => "topic saved",
        Done::CredentialSaved => "credential saved",
        Done::CredentialRemoved => "credential removed",
        Done::SettingSaved => "setting saved",
    };
    format!("{what}: {name}\n")
}
