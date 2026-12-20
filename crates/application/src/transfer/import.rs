//! Use case: import memory files, such as the Markdown files of Claude Code auto memory.

use std::collections::HashMap;
use std::path::PathBuf;

use rustymem_domain::{
    Body, Description, DomainError, Field, Memory, MemoryKind, MemoryName, Pin, Reason, Status,
    Timestamp, TopicName,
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
    pub replace: bool,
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
    pub kept: u32,
    pub skipped: Vec<Skipped>,
}

/// Validates every file and stores the valid ones in one transaction; a memory that is already
/// stored is kept unless the input asks to replace it.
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
        let mut built = Vec::new();
        for raw in self.source.read_dir(&input.dir)? {
            match build(&raw, &lookup, &default_topic, now) {
                Ok(memory) => built.push((raw.file.clone(), memory)),
                Err(error) => report.skipped.push(Skipped {
                    file: raw.file.clone(),
                    error,
                }),
            }
        }
        let valid = without_duplicates(built, &mut report);
        if input.dry_run {
            for memory in &valid {
                let stored = self.memories.find(&memory.name)?.is_some();
                tally(&mut report, stored, input.replace);
            }
            return Ok(report);
        }
        self.work
            .run(&mut || self.store_all(&valid, input.replace, now, &mut report))?;
        Ok(report)
    }

    // Inserts new memories; stored ones are replaced, keeping their creation time, or kept.
    fn store_all(
        &self,
        valid: &[Memory],
        replace: bool,
        now: Timestamp,
        report: &mut ImportReport,
    ) -> Result<(), AppError> {
        for memory in valid {
            let existing = self.memories.find(&memory.name)?;
            tally(report, existing.is_some(), replace);
            match existing {
                None => {
                    self.topics.ensure(&memory.topic, now)?;
                    self.memories.insert(memory)?;
                }
                Some(stored) if replace => {
                    let mut replacement = memory.clone();
                    replacement.created = stored.created;
                    self.topics.ensure(&memory.topic, now)?;
                    self.memories.update(&replacement)?;
                }
                Some(_) => {}
            }
        }
        Ok(())
    }
}

/// The memories whose name no other file of the import uses; every file of a shared name is
/// skipped, so the dry run and the import follow the same plan and none wins by file order.
fn without_duplicates(built: Vec<(String, Memory)>, report: &mut ImportReport) -> Vec<Memory> {
    let mut uses: HashMap<MemoryName, u32> = HashMap::new();
    for (_, memory) in &built {
        *uses.entry(memory.name.clone()).or_default() += 1;
    }
    let mut valid = Vec::new();
    for (file, memory) in built {
        if uses.get(&memory.name).copied().unwrap_or(0) > 1 {
            report.skipped.push(Skipped {
                file,
                error: DomainError::new(Field::MemoryName, Reason::Duplicate),
            });
        } else {
            valid.push(memory);
        }
    }
    valid
}

/// Adds one memory to the right counter.
fn tally(report: &mut ImportReport, stored: bool, replace: bool) {
    match (stored, replace) {
        (false, _) => report.added += 1,
        (true, true) => report.replaced += 1,
        (true, false) => report.kept += 1,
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
