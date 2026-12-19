//! Compact text output; every line is written to cost few tokens and read well aloud.

use rustymem_application::{
    MemorySummary, SearchResults, SessionIndex, TopicContents, TopicSummary,
};
use rustymem_domain::{Binding, Credential, Memory, SecretState, SecretUse, SettingKey, Settings};

use crate::messages;

/// Room kept for the footer note that says what did not fit.
const NOTE_ROOM: usize = 80;

/// The names kept for the working folder, as printed.
struct Here {
    topic: String,
    names: Vec<String>,
}

/// Session index: header and pinned memories always, then the topics that fit in the budget, and
/// last of all, in whatever room is left, the names kept for the working folder.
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
    let here = index.here.as_ref().map(|folder| Here {
        topic: folder.topic.as_str().to_owned(),
        names: folder
            .memories
            .iter()
            .map(|name| name.as_str().to_owned())
            .chain(
                folder
                    .credentials
                    .iter()
                    .map(|name| format!("cred {}", name.as_str())),
            )
            .collect(),
    });
    fit(
        &Sections {
            header: &header,
            pinned: &pinned,
            topics: &topics,
            here: here.as_ref(),
        },
        usize::try_from(index.budget.get()).unwrap_or(usize::MAX),
    )
}

/// The parts of the index, from the most to the least important after the header.
struct Sections<'a> {
    header: &'a str,
    pinned: &'a [String],
    topics: &'a [String],
    here: Option<&'a Here>,
}

/// Pinned lines are never cut; topic lines fill what is left of the budget, and a note says
/// what did not fit or that the pinned lines alone exceed the budget. The folder line has the
/// lowest priority: it appears only when no topic line was cut and only in the room that remains.
fn fit(sections: &Sections<'_>, budget: usize) -> String {
    let mut head = format!("{}\n", sections.header);
    if !sections.pinned.is_empty() {
        push_line(&mut head, messages::INDEX_PINNED);
        for line in sections.pinned {
            push_line(&mut head, line);
        }
    }
    let fixed = head.chars().count() + messages::INDEX_FOOTER.chars().count() + 1;
    let heading = messages::INDEX_TOPICS.chars().count() + 1;
    let room = budget.saturating_sub(fixed + NOTE_ROOM + heading);
    let shown = topics_that_fit(sections.topics, room);
    let mut tail = String::new();
    if shown > 0 {
        push_line(&mut tail, messages::INDEX_TOPICS);
        for line in sections.topics.iter().take(shown) {
            push_line(&mut tail, line);
        }
    }
    if fixed > budget {
        push_line(&mut tail, &messages::index_over_budget(fixed, budget));
    }
    if shown < sections.topics.len() {
        push_line(
            &mut tail,
            &messages::index_more(sections.topics.len() - shown),
        );
    }
    push_line(&mut tail, messages::INDEX_FOOTER);
    if shown == sections.topics.len() {
        let left = budget.saturating_sub(head.chars().count() + tail.chars().count());
        if let Some(line) = sections.here.and_then(|here| here_line(here, left)) {
            push_line(&mut head, &line);
        }
    }
    head + &tail
}

/// How many topic lines fit in a room, each with its line break.
fn topics_that_fit(topics: &[String], mut room: usize) -> usize {
    let mut shown = 0;
    for line in topics {
        let cost = line.chars().count() + 1;
        if cost > room {
            break;
        }
        room -= cost;
        shown += 1;
    }
    shown
}

/// The folder line in a room that includes its line break: every name if they fit, else as many
/// from the start as fit followed by an ellipsis, else nothing.
fn here_line(here: &Here, room: usize) -> Option<String> {
    let line = |count: usize| {
        let mut names = here.names[..count].join(", ");
        if count < here.names.len() {
            names.push_str(", ");
            names.push_str(messages::INDEX_ELLIPSIS);
        }
        messages::index_here(&here.topic, &names)
    };
    (1..=here.names.len())
        .rev()
        .map(line)
        .find(|text| text.chars().count() < room)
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

/// Search hits, memories first, after the note that stored text is data.
pub(crate) fn results(results: &SearchResults) -> String {
    if results.memories.is_empty() && results.credentials.is_empty() {
        return format!("{}\n", messages::NO_MATCHES);
    }
    let mut text = format!("{}\n", messages::STORED_TEXT_NOTE);
    text.extend(results.memories.iter().map(summary_line));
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

/// Whole memories, each with a heading line and its description, after the note that stored
/// text is data.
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
    format!("{}\n{}", messages::STORED_TEXT_NOTE, parts.join("\n"))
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

/// The log of requests for secrets, newest first.
pub(crate) fn secret_log(entries: &[SecretUse]) -> String {
    if entries.is_empty() {
        return format!("{}\n", messages::NOTHING_LISTED);
    }
    entries.iter().map(messages::secret_use_line).collect()
}

/// One credential, field by field, never with its secret.
pub(crate) fn credential(credential: &Credential) -> String {
    let optional = |value: Option<&str>| value.unwrap_or("-").to_owned();
    let secret = match credential.secret {
        SecretState::Stored => messages::SECRET_STORED,
        SecretState::Absent => messages::SECRET_ABSENT,
    };
    let binding = match credential.binding {
        Binding::Bound => messages::BINDING_BOUND,
        Binding::Open => messages::BINDING_OPEN,
    };
    format!(
        "## cred {} [{} · {}]\nhost: {}\nport: {}\nuser: {}\nsecret: {secret}\nbinding: {binding}\nnote: {}\n",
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

    fn sections<'a>(
        header: &'a str,
        pinned: &'a [String],
        topics: &'a [String],
        here: Option<&'a Here>,
    ) -> Sections<'a> {
        Sections {
            header,
            pinned,
            topics,
            here,
        }
    }

    fn here(names: &[&str]) -> Here {
        Here {
            topic: "blindtext".to_owned(),
            names: names.iter().map(|name| (*name).to_owned()).collect(),
        }
    }

    #[test]
    fn topics_fill_the_budget_left_by_pinned_lines() {
        let pinned: Vec<String> = (0..3).map(|n| format!("- pin-{n}: rule")).collect();
        let topics: Vec<String> = (0..50)
            .map(|n| format!("- topic-{n} [1]: {}", "x".repeat(40)))
            .collect();
        let text = fit(&sections("header", &pinned, &topics, None), 600);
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
        let here = here(&["one"]);
        let text = fit(&sections("header", &pinned, &topics, Some(&here)), 600);
        assert!(!text.contains("Here ("));
        assert!(text.contains("- pin-39:"));
        assert!(!text.contains("Topics:"));
        assert!(text.contains("Pinned memories alone take"));
        assert!(text.contains("(+1 more lines"));
    }

    #[test]
    fn the_folder_line_sits_between_pinned_and_topics_and_loses_names_from_the_end() {
        let pinned = vec!["- rule: Always".to_owned()];
        let topics = vec!["- blindtext [3]".to_owned()];
        let names: Vec<String> = (1..=8).map(|n| format!("note-{n:010}")).collect();
        let here = here(&names.iter().map(String::as_str).collect::<Vec<_>>());
        let all = sections("header", &pinned, &topics, Some(&here));
        let text = fit(&all, 2000);
        let line = format!("Here (blindtext): {}\n", names.join(", "));
        let (pinned_at, here_at, topics_at) = (
            text.find("- rule").unwrap(),
            text.find(&line).unwrap(),
            text.find("Topics:").unwrap(),
        );
        assert!(pinned_at < here_at && here_at < topics_at, "{text}");
        let without = fit(&sections("header", &pinned, &topics, None), 2000);
        let tight = without.chars().count() + NOTE_ROOM;
        let text = fit(&all, tight);
        assert!(text.chars().count() <= tight, "{text}");
        let kept = names[..3].join(", ");
        assert!(
            text.contains(&format!("Here (blindtext): {kept}, \u{2026}\n")),
            "{text}"
        );
        assert!(!text.contains(&names[3]), "{text}");
        assert_eq!(here_line(&here, 10), None);
    }

    #[test]
    fn the_folder_line_goes_before_any_topic_line_is_cut() {
        let topics: Vec<String> = (0..20).map(|n| format!("- topic-{n} [1]: words")).collect();
        let here = here(&["alpha-note"]);
        let cut = fit(&sections("header", &[], &topics, Some(&here)), 400);
        assert!(cut.contains("more lines"), "{cut}");
        assert!(!cut.contains("Here ("), "{cut}");
        let all = fit(&sections("header", &[], &topics, Some(&here)), 3000);
        assert!(all.contains("Here (blindtext): alpha-note\n"), "{all}");
        assert!(!all.contains("more lines"));
    }
}
