//! Memory commands.

use rustymem_application::{
    AddMemory, AddMemoryInput, AppError, AppendMemory, ChangeMemoryStatus, EditMemory,
    EditMemoryInput, ListInput, MemoryQueries, Search, SearchInput, SearchScope, StatusChange,
};

use super::{Services, text_or_stdin};
use crate::cli::{AddArgs, EditArgs};
use crate::views::{self, MemoryView, ResultsView, SummaryView};
use crate::{messages, render};

/// `find`: best hits for some words.
pub(super) fn find(
    services: &Services<'_>,
    text: String,
    topic: Option<String>,
    limit: Option<u32>,
    json: bool,
) -> Result<String, AppError> {
    let results = Search::new(services.search).run(&SearchInput {
        text,
        topic,
        limit,
        scope: SearchScope::Everything,
    })?;
    if json {
        views::json(&ResultsView::from(&results))
    } else {
        Ok(render::results(&results))
    }
}

/// `show`: whole memories.
pub(super) fn show(
    services: &Services<'_>,
    names: &[String],
    json: bool,
) -> Result<String, AppError> {
    let memories =
        MemoryQueries::new(services.memories, services.clock).show(names, services.work)?;
    if json {
        views::json(&memories.iter().map(MemoryView::from).collect::<Vec<_>>())
    } else {
        Ok(render::memories(&memories))
    }
}

/// `list`: memory summaries.
pub(super) fn list(
    services: &Services<'_>,
    input: &ListInput,
    json: bool,
) -> Result<String, AppError> {
    let memories = MemoryQueries::new(services.memories, services.clock).list(input)?;
    if json {
        views::json(&memories.iter().map(SummaryView::from).collect::<Vec<_>>())
    } else {
        Ok(render::summaries(&memories))
    }
}

/// `add`: a new memory.
pub(super) fn add(services: &Services<'_>, args: &AddArgs) -> Result<String, AppError> {
    let input = AddMemoryInput {
        name: args.name.clone(),
        topic: args.topic.clone(),
        kind: args.kind.clone(),
        description: args.description.clone(),
        body: args
            .body
            .as_deref()
            .map(text_or_stdin)
            .transpose()?
            .unwrap_or_default(),
        pinned: args.pin,
        replace: args.replace,
    };
    let memory = AddMemory::new(
        services.memories,
        services.topics,
        services.work,
        services.clock,
    )
    .execute(&input)?;
    Ok(messages::saved(
        messages::Done::MemorySaved,
        memory.name.as_str(),
    ))
}

/// `edit`: changed fields of a memory.
pub(super) fn edit(services: &Services<'_>, args: &EditArgs) -> Result<String, AppError> {
    let pinned = match (args.pin, args.unpin) {
        (true, _) => Some(true),
        (_, true) => Some(false),
        _ => None,
    };
    let input = EditMemoryInput {
        name: args.name.clone(),
        topic: args.topic.clone(),
        kind: args.kind.clone(),
        description: args.description.clone(),
        body: args.body.as_deref().map(text_or_stdin).transpose()?,
        pinned,
    };
    let memory = EditMemory::new(
        services.memories,
        services.topics,
        services.work,
        services.clock,
    )
    .execute(&input)?;
    Ok(messages::saved(
        messages::Done::MemoryUpdated,
        memory.name.as_str(),
    ))
}

/// `append`: a paragraph at the end of a memory.
pub(super) fn append(services: &Services<'_>, name: &str, text: &str) -> Result<String, AppError> {
    let memory = AppendMemory::new(services.memories, services.work, services.clock)
        .execute(name, &text_or_stdin(text)?)?;
    Ok(messages::saved(
        messages::Done::MemoryAppended,
        memory.name.as_str(),
    ))
}

/// `rm`: archive, or purge for good.
pub(super) fn remove(services: &Services<'_>, name: &str, purge: bool) -> Result<String, AppError> {
    let change = if purge {
        StatusChange::Purge
    } else {
        StatusChange::Archive
    };
    ChangeMemoryStatus::new(services.memories, services.work, services.clock)
        .execute(name, change)?;
    Ok(messages::saved(
        if purge {
            messages::Done::MemoryPurged
        } else {
            messages::Done::MemoryArchived
        },
        name,
    ))
}

/// `restore`: back to active.
pub(super) fn restore(services: &Services<'_>, name: &str) -> Result<String, AppError> {
    ChangeMemoryStatus::new(services.memories, services.work, services.clock)
        .execute(name, StatusChange::Restore)?;
    Ok(messages::saved(messages::Done::MemoryRestored, name))
}
