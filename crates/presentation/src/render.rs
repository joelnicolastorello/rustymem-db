//! Compact text output; every line is written to cost few tokens and read well aloud.

use rustymem_application::{
    MemorySummary, SearchResults, SessionIndex, TopicContents, TopicSummary,
};
use rustymem_domain::{Credential, Memory, SecretState, SettingKey, Settings};

use crate::messages;

/// Room kept for the footer note that says what did not fit.
const NOTE_ROOM: usize = 80;

/// Session index: header and pinned memories always, then the topics that fit in the budget.
pub(crate) fn index(index: &SessionIndex) -> String {
    let total: u32 = index.topics.iter().map(|topic| topic.memories).sum();
    let header = messages::index_header(total, index.topics.len());
    let pinned: Vec<String> = index
        .pinned
        .iter()
        .map(|memory| {
            format!(
                "- {}: {}",
                memory.name.as_str(),
                memory.description.as_str()
            )
        })
        .collect();
    let topics: Vec<String> = index
        .topics
        .iter()
        .filter(|topic| topic.memories + topic.credentials > 0)
        .map(topic_line)
        .collect();
    fit(
        &header,
        &pinned,
        &topics,
        usize::try_from(index.budget.get()).unwrap_or(usize::MAX),
    )
}

/// Pinned lines are never cut; topic lines fill what is left of the budget, and a note says
/// what did not fit or that the pinned lines alone exceed the budget.
fn fit(header: &str, pinned: &[String], topics: &[String], budget: usize) -> String {
    let mut text = format!("{header}\n");
    if !pinned.is_empty() {
        push_line(&mut text, messages::INDEX_PINNED);
        for line in pinned {
            push_line(&mut text, line);
        }
    }
    let fixed = text.chars().count() + messages::INDEX_FOOTER.chars().count() + 1;
    let heading = messages::INDEX_TOPICS.chars().count() + 1;
    let mut room = budget.saturating_sub(fixed + NOTE_ROOM + heading);
    let mut shown = 0;
    for line in topics {
        let cost = line.chars().count() + 1;
        if cost > room {
            break;
        }
        room -= cost;
        shown += 1;
    }
    if shown > 0 {
        push_line(&mut text, messages::INDEX_TOPICS);
        for line in topics.iter().take(shown) {
            push_line(&mut text, line);
        }
    }
    if fixed > budget {
        push_line(&mut text, &messages::index_over_budget(fixed, budget));
    }
    if shown < topics.len() {
        push_line(&mut text, &messages::index_more(topics.len() - shown));
    }
    push_line(&mut text, messages::INDEX_FOOTER);
    text
}

/// Adds one line and its line break.
fn push_line(text: &mut String, line: &str) {
    text.push_str(line);
    text.push('\n');
}

/// `- name [memories +credentials]: description`.
fn topic_line(topic: &TopicSummary) -> String {
    let credentials = if topic.credentials > 0 {
        format!(" +{} cred", topic.credentials)
    } else {
        String::new()
    };
    let description = topic
        .description
        .as_ref()
        .map_or(String::new(), |text| format!(": {}", text.as_str()));
    format!(
        "- {} [{}{credentials}]{description}",
        topic.name.as_str(),
        topic.memories
    )
}

/// `- name [topic]: description`, with markers for pinned and archived.
fn summary_line(memory: &MemorySummary) -> String {
    let mut marks = String::new();
    if memory.pin.is_pinned() {
        marks.push_str(" pinned");
    }
    if memory.status.is_archived() {
        marks.push_str(" archived");
    }
    format!(
        "- {} [{}{marks}]: {}\n",
        memory.name.as_str(),
        memory.topic.as_str(),
        memory.description.as_str()
    )
}

/// `* cred name [topic] kind user@host:port: note`.
fn credential_line(credential: &Credential) -> String {
    let user = credential
        .username
        .as_ref()
        .map_or(String::new(), |user| format!("{}@", user.as_str()));
    let host = credential.host.as_ref().map_or("-", |host| host.as_str());
    let port = credential
        .port
        .map_or(String::new(), |port| format!(":{}", port.get()));
    let note = credential
        .note
        .as_ref()
        .map_or(String::new(), |note| format!(": {}", note.as_str()));
    format!(
        "* cred {} [{}] {} {user}{host}{port}{note}\n",
        credential.name.as_str(),
        credential.topic.as_str(),
        credential.kind.as_str()
    )
}

/// Search hits, memories first.
pub(crate) fn results(results: &SearchResults) -> String {
    if results.memories.is_empty() && results.credentials.is_empty() {
        return format!("{}\n", messages::NO_MATCHES);
    }
    let mut text: String = results.memories.iter().map(summary_line).collect();
    text.extend(results.credentials.iter().map(credential_line));
    text
}

/// A listing of memory summaries.
pub(crate) fn summaries(memories: &[MemorySummary]) -> String {
    if memories.is_empty() {
        return format!("{}\n", messages::NOTHING_LISTED);
    }
    memories.iter().map(summary_line).collect()
}

/// Whole memories, each with a heading line and its description.
pub(crate) fn memories(memories: &[Memory]) -> String {
    let parts: Vec<String> = memories
        .iter()
        .map(|memory| {
            let pinned = if memory.pin.is_pinned() {
                " · pinned"
            } else {
                ""
            };
            let archived = if memory.status.is_archived() {
                " · archived"
            } else {
                ""
            };
            format!(
                "## {} [{} · {}{pinned}{archived} · {}]\n{}\n\n{}\n",
                memory.name.as_str(),
                memory.topic.as_str(),
                memory.kind.as_str(),
                memory.updated.civil_date(),
                memory.description.as_str(),
                memory.body.as_str()
            )
        })
        .collect();
    parts.join("\n")
}

/// Every topic.
pub(crate) fn topics(topics: &[TopicSummary]) -> String {
    if topics.is_empty() {
        return format!("{}\n", messages::NOTHING_LISTED);
    }
    lines(topics.iter().map(topic_line))
}

/// One topic with its memories and credentials.
pub(crate) fn topic_contents(contents: &TopicContents) -> String {
    let mut text = format!("{}\n", topic_line(&contents.topic));
    text.extend(contents.memories.iter().map(summary_line));
    text.extend(contents.credentials.iter().map(credential_line));
    text
}

/// Credential lines.
pub(crate) fn credentials(credentials: &[Credential]) -> String {
    if credentials.is_empty() {
        return format!("{}\n", messages::NOTHING_LISTED);
    }
    credentials.iter().map(credential_line).collect()
}

/// One credential, field by field, never with its secret.
pub(crate) fn credential(credential: &Credential) -> String {
    let optional = |value: Option<&str>| value.unwrap_or("-").to_owned();
    let secret = match credential.secret {
        SecretState::Stored => messages::SECRET_STORED,
        SecretState::Absent => messages::SECRET_ABSENT,
    };
    format!(
        "## cred {} [{} · {}]\nhost: {}\nport: {}\nuser: {}\nsecret: {secret}\nnote: {}\n",
        credential.name.as_str(),
        credential.topic.as_str(),
        credential.kind.as_str(),
        optional(credential.host.as_ref().map(rustymem_domain::Host::as_str)),
        credential
            .port
            .map_or_else(|| "-".to_owned(), |port| port.get().to_string()),
        optional(
            credential
                .username
                .as_ref()
                .map(rustymem_domain::Username::as_str)
        ),
        optional(
            credential
                .note
                .as_ref()
                .map(rustymem_domain::Description::as_str)
        ),
    )
}

/// Every setting as `key = value`.
pub(crate) fn settings(settings: &Settings) -> String {
    lines(
        SettingKey::ALL
            .into_iter()
            .map(|key| format!("{} = {}", key.as_str(), settings.value_of(key))),
    )
}

/// Joins lines, each ending with a line break.
fn lines(items: impl Iterator<Item = String>) -> String {
    let mut text = items.collect::<Vec<_>>().join("\n");
    text.push('\n');
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topics_fill_the_budget_left_by_pinned_lines() {
        let pinned: Vec<String> = (0..3).map(|n| format!("- pin-{n}: rule")).collect();
        let topics: Vec<String> = (0..50)
            .map(|n| format!("- topic-{n} [1]: {}", "x".repeat(40)))
            .collect();
        let text = fit("header", &pinned, &topics, 600);
        assert!(text.chars().count() <= 600, "{}", text.chars().count());
        assert!(text.contains("- pin-2: rule"));
        assert!(text.contains("- topic-0 [1]"));
        assert!(text.contains("more lines"));
        assert!(!text.contains("Pinned memories alone"));
        assert!(text.ends_with(&format!("{}\n", messages::INDEX_FOOTER)));
    }

    #[test]
    fn pinned_lines_are_never_cut() {
        let pinned: Vec<String> = (0..40)
            .map(|n| format!("- pin-{n}: {}", "x".repeat(40)))
            .collect();
        let topics = vec!["- general [3]".to_owned()];
        let text = fit("header", &pinned, &topics, 600);
        assert!(text.contains("- pin-39:"));
        assert!(!text.contains("Topics:"));
        assert!(text.contains("Pinned memories alone take"));
        assert!(text.contains("(+1 more lines"));
    }
}
