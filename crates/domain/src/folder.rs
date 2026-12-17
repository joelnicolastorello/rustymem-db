//! Matching a working folder to a topic.

use std::path::{Component, Path};

use crate::text::TopicName;

/// The topic that names a folder: the deepest path component that equals a topic name, or has it
/// as one of its words (split on every character that is not a letter or a digit), ignoring case.
/// A whole component wins over a word; among equals the first topic in the given order wins.
#[must_use]
pub fn topic_for_folder<'a>(folder: &Path, topics: &'a [TopicName]) -> Option<&'a TopicName> {
    folder.components().rev().find_map(|component| {
        let Component::Normal(part) = component else {
            return None;
        };
        let text = part.to_string_lossy().to_lowercase();
        let named = |topic: &&TopicName| topic.as_str() == text;
        let among_words = |topic: &&TopicName| {
            text.split(|c: char| !c.is_alphanumeric())
                .any(|word| word == topic.as_str())
        };
        topics
            .iter()
            .find(named)
            .or_else(|| topics.iter().find(among_words))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn topics(names: &[&str]) -> Vec<TopicName> {
        names
            .iter()
            .map(|name| TopicName::new(name).unwrap())
            .collect()
    }

    fn matched(folder: &str, names: &[&str]) -> Option<String> {
        let topics = topics(names);
        topic_for_folder(Path::new(folder), &topics).map(|topic| topic.as_str().to_owned())
    }

    #[test]
    fn a_word_of_a_component_names_the_topic() {
        let found = matched(
            "/Users/x/Documents/proyectos/blindtext-deepseek",
            &["blindtext", "work"],
        );
        assert_eq!(found.as_deref(), Some("blindtext"));
    }

    #[test]
    fn the_deepest_component_wins() {
        let found = matched("/home/x/work/blindtext/src", &["blindtext", "work"]);
        assert_eq!(found.as_deref(), Some("blindtext"));
        let found = matched("/home/x/blindtext/work", &["blindtext", "work"]);
        assert_eq!(found.as_deref(), Some("work"));
    }

    #[test]
    fn a_whole_component_matches_names_with_separators_and_ignores_case() {
        let found = matched("/srv/Repro-Server", &["repro-server", "repro"]);
        assert_eq!(found.as_deref(), Some("repro-server"));
        let found = matched("/srv/BlindText.old", &["blindtext"]);
        assert_eq!(found.as_deref(), Some("blindtext"));
    }

    #[test]
    fn partial_words_and_other_folders_match_nothing() {
        assert_eq!(matched("/home/x/blindtexts", &["blindtext"]), None);
        assert_eq!(matched("/home/x/other", &["blindtext"]), None);
        assert_eq!(matched("/", &["blindtext"]), None);
        assert_eq!(matched("/home/x/blindtext", &[]), None);
    }

    #[test]
    fn one_topic_is_chosen_when_several_match_the_same_component() {
        let found = matched("/p/blindtext-deepseek", &["blindtext", "deepseek"]);
        assert_eq!(found.as_deref(), Some("blindtext"));
    }
}
