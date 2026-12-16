//! Use case: import memory files, such as the Markdown files of Claude Code auto memory.

use std::collections::HashMap;
use std::path::PathBuf;

use rustymem_domain::{
    Body, Description, DomainError, Memory, MemoryKind, MemoryName, Pin, Status, Timestamp,
    TopicName,
};

use crate::error::AppError;
use crate::ports::{Clock, MemoryRepository, MemorySource, TopicRepository, UnitOfWork};
use crate::views::{RawMapping, RawMemory};

/// What to import, as received from the edge.
#[derive(Debug, Clone)]
pub struct ImportInput {
    pub dir: PathBuf,
    pub map: Option<PathBuf>,
    pub default_topic: String,
    pub dry_run: bool,
}

/// A file that was not imported and why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Skipped {
    pub file: String,
    pub error: DomainError,
}

/// Outcome of an import.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ImportReport {
    pub added: u32,
    pub replaced: u32,
    pub skipped: Vec<Skipped>,
}

/// Validates every file and stores the valid ones in one transaction; re-importing replaces.
pub struct ImportMemories<'a> {
    source: &'a dyn MemorySource,
    memories: &'a dyn MemoryRepository,
    topics: &'a dyn TopicRepository,
    work: &'a dyn UnitOfWork,
    clock: &'a dyn Clock,
}

impl<'a> ImportMemories<'a> {
    /// Wires the use case.
    #[must_use]
    pub fn new(
        source: &'a dyn MemorySource,
        memories: &'a dyn MemoryRepository,
        topics: &'a dyn TopicRepository,
        work: &'a dyn UnitOfWork,
        clock: &'a dyn Clock,
    ) -> Self {
        Self {
            source,
            memories,
            topics,
            work,
            clock,
        }
    }

    /// Reads, validates and stores; with `dry_run` only counts.
    pub fn execute(&self, input: &ImportInput) -> Result<ImportReport, AppError> {
        let default_topic = TopicName::new(&input.default_topic)?;
        let mapping = match &input.map {
            Some(file) => self.source.read_mapping(file)?,
            None => Vec::new(),
        };
        let lookup: HashMap<&str, &RawMapping> = mapping
            .iter()
            .map(|entry| (entry.name.as_str(), entry))
            .collect();
        let now = self.clock.now();
        let mut report = ImportReport::default();
        let mut valid = Vec::new();
        for raw in self.source.read_dir(&input.dir)? {
            match build(&raw, &lookup, &default_topic, now) {
                Ok(memory) => valid.push(memory),
                Err(error) => report.skipped.push(Skipped {
                    file: raw.file.clone(),
                    error,
                }),
            }
        }
        if input.dry_run {
            for memory in &valid {
                count(&mut report, self.memories.find(&memory.name)?.is_some());
            }
            return Ok(report);
        }
        self.work
            .run(&mut || self.store_all(&valid, now, &mut report))?;
        Ok(report)
    }

    // Inserts new memories and replaces existing ones, keeping their creation time.
    fn store_all(
        &self,
        valid: &[Memory],
        now: Timestamp,
        report: &mut ImportReport,
    ) -> Result<(), AppError> {
        for memory in valid {
            self.topics.ensure(&memory.topic, now)?;
            if let Some(existing) = self.memories.find(&memory.name)? {
                let mut replacement = memory.clone();
                replacement.created = existing.created;
                self.memories.update(&replacement)?;
                count(report, true);
            } else {
                self.memories.insert(memory)?;
                count(report, false);
            }
        }
        Ok(())
    }
}

/// Adds one memory to the right counter.
fn count(report: &mut ImportReport, existed: bool) {
    if existed {
        report.replaced += 1;
    } else {
        report.added += 1;
    }
}

/// Turns a raw file into a memory; the map decides topic and pin, unknown kinds become `reference`.
fn build(
    raw: &RawMemory,
    lookup: &HashMap<&str, &RawMapping>,
    default_topic: &TopicName,
    now: Timestamp,
) -> Result<Memory, DomainError> {
    let name = MemoryName::new(raw.name.as_deref().unwrap_or_default())?;
    let mapped = lookup.get(name.as_str());
    let topic = match (mapped, &raw.topic) {
        (Some(entry), _) => TopicName::new(&entry.topic)?,
        (None, Some(topic)) => TopicName::new(topic)?,
        (None, None) => default_topic.clone(),
    };
    let body = Body::new(&raw.body)?;
    let description = match &raw.description {
        Some(text) if !text.trim().is_empty() => Description::excerpt(text)?,
        _ => Description::excerpt(body.as_str()).or_else(|_| Description::new(name.as_str()))?,
    };
    let kind = raw.kind.as_deref().map_or(MemoryKind::Reference, |kind| {
        MemoryKind::parse(kind).unwrap_or(MemoryKind::Reference)
    });
    Ok(Memory {
        name,
        topic,
        kind,
        description,
        body,
        pin: Pin::from_flag(raw.pinned || mapped.is_some_and(|entry| entry.pinned)),
        status: Status::from_archived(raw.archived),
        created: now,
        updated: now,
    })
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{Field, Reason};

    use super::*;

    fn raw(name: &str) -> RawMemory {
        RawMemory {
            file: format!("{name}.md"),
            name: Some(name.to_owned()),
            body: "First line.\nMore.".to_owned(),
            ..RawMemory::default()
        }
    }

    #[test]
    fn the_map_sets_topic_and_pin_and_the_body_fills_the_description() {
        let entry = RawMapping {
            name: "rule".to_owned(),
            topic: "user".to_owned(),
            pinned: true,
        };
        let lookup = HashMap::from([("rule", &entry)]);
        let topic = TopicName::new("general").unwrap();
        let memory = build(
            &raw("rule"),
            &lookup,
            &topic,
            Timestamp::from_unix_seconds(0),
        )
        .unwrap();
        assert_eq!(memory.topic.as_str(), "user");
        assert!(memory.pin.is_pinned());
        assert_eq!(memory.description.as_str(), "First line.");
        assert_eq!(memory.kind, MemoryKind::Reference);
        let other = build(
            &raw("other"),
            &lookup,
            &topic,
            Timestamp::from_unix_seconds(0),
        )
        .unwrap();
        assert_eq!(other.topic.as_str(), "general");
    }

    #[test]
    fn bad_names_are_reported() {
        let lookup = HashMap::new();
        let topic = TopicName::new("general").unwrap();
        let error = build(
            &raw("Bad Name"),
            &lookup,
            &topic,
            Timestamp::from_unix_seconds(0),
        );
        assert_eq!(
            error.unwrap_err(),
            DomainError::new(Field::MemoryName, Reason::BadCharacter)
        );
    }
}
