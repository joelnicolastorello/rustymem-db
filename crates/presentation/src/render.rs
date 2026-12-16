//! Compact text output; every line is written to cost few tokens and read well aloud.

use rustymem_application::{
    MemorySummary, SearchResults, SessionIndex, TopicContents, TopicSummary,
};
use rustymem_domain::{Credential, Memory, SecretState, SettingKey, Settings, Timestamp};

use crate::messages;

/// Session index: header, pinned memories and topics within the character budget.
pub(crate) fn index(index: &SessionIndex) -> String {
    let total: u32 = index.topics.iter().map(|topic| topic.memories).sum();
    let header = messages::index_header(total, index.topics.len());
    let mut lines = Vec::new();
    if !index.pinned.is_empty() {
        lines.push(messages::INDEX_PINNED.to_owned());
        lines.extend(index.pinned.iter().map(|memory| {
            format!(
                "- {}: {}",
                memory.name.as_str(),
                memory.description.as_str()
            )
        }));
    }
    let topics: Vec<&TopicSummary> = index
        .topics
        .iter()
        .filter(|topic| topic.memories + topic.credentials > 0)
        .collect();
    if !topics.is_empty() {
        lines.push(messages::INDEX_TOPICS.to_owned());
        lines.extend(topics.into_iter().map(topic_line));
    }
    fit(
        &header,
        &lines,
        usize::try_from(index.budget.get()).unwrap_or(usize::MAX),
    )
}

/// Keeps whole lines while they fit in the budget and says how many were left out.
fn fit(header: &str, lines: &[String], budget: usize) -> String {
    let reserve = header.len() + messages::INDEX_FOOTER.len() + 80;
    let mut text = format!("{header}\n");
    let mut used = reserve;
    let mut shown = 0;
    for line in lines {
        let cost = line.chars().count() + 1;
        if used + cost > budget {
            break;
        }
        text.push_str(line);
        text.push('\n');
        used += cost;
        shown += 1;
    }
    if shown < lines.len() {
        text.push_str(&messages::index_more(lines.len() - shown));
        text.push('\n');
    }
    text.push_str(messages::INDEX_FOOTER);
    text.push('\n');
    text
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
                date(memory.updated),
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

/// Calendar date in UTC, as `YYYY-MM-DD`.
pub(crate) fn date(timestamp: Timestamp) -> String {
    let days = timestamp.unix_seconds().div_euclid(86_400) + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let shifted_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * shifted_month + 2) / 5 + 1;
    let month = if shifted_month < 10 {
        shifted_month + 3
    } else {
        shifted_month - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_are_civil_utc() {
        assert_eq!(date(Timestamp::from_unix_seconds(0)), "1970-01-01");
        assert_eq!(
            date(Timestamp::from_unix_seconds(1_797_379_200)),
            "2026-12-16"
        );
        assert_eq!(
            date(Timestamp::from_unix_seconds(951_782_400)),
            "2000-02-29"
        );
    }

    #[test]
    fn the_index_keeps_whole_lines_within_budget() {
        let lines: Vec<String> = (0..50)
            .map(|n| format!("- line-{n}: {}", "x".repeat(40)))
            .collect();
        let text = fit("header", &lines, 600);
        assert!(text.chars().count() <= 600, "{}", text.chars().count());
        assert!(text.contains("more lines"));
        assert!(text.ends_with(&format!("{}\n", messages::INDEX_FOOTER)));
    }
}
