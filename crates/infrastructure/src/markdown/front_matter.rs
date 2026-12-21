//! The small subset of YAML front matter that memory files use.

/// Fields read from a front matter block.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct FrontMatter {
    pub name: Option<String>,
    pub description: Option<String>,
    pub kind: Option<String>,
    pub topic: Option<String>,
    pub pinned: bool,
    pub archived: bool,
}

/// Keys this reader knows; a block with none of them is not front matter.
const KNOWN_KEYS: [&str; 6] = ["name", "description", "type", "topic", "pinned", "status"];

/// Splits a file into its front matter block, when it has one, and its body. The block ends at
/// a line that is exactly `---` (with `\n` or `\r\n`); a block without any key this reader
/// knows, whatever its value, is not front matter, and the whole text stays the body.
pub(super) fn split(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    let mut start = 0;
    for line in rest.split_inclusive('\n') {
        let bare = line.strip_suffix('\n').unwrap_or(line);
        if bare.strip_suffix('\r').unwrap_or(bare) == "---" {
            let block = rest.get(..start).unwrap_or_default();
            if !block
                .lines()
                .filter_map(entry)
                .any(|(key, _)| is_known(key))
            {
                return (None, text);
            }
            return (
                Some(block),
                rest.get(start + line.len()..).unwrap_or_default(),
            );
        }
        start += line.len();
    }
    (None, text)
}

/// A `key: value` line, trimmed, at any indentation.
fn entry(line: &str) -> Option<(&str, &str)> {
    let (key, value) = line.trim().split_once(':')?;
    Some((key.trim(), value.trim()))
}

/// Whether the reader reads this key.
fn is_known(key: &str) -> bool {
    KNOWN_KEYS.contains(&key)
}

/// Reads `key: value` lines at any indentation; a known key that appears twice, with any
/// value, is an error that names it.
pub(super) fn parse(block: &str) -> Result<FrontMatter, String> {
    let mut fields = FrontMatter::default();
    let mut seen: Vec<&str> = Vec::new();
    for (key, value) in block.lines().filter_map(entry) {
        if !is_known(key) {
            continue;
        }
        if seen.contains(&key) {
            return Err(key.to_owned());
        }
        seen.push(key);
        let value = unquote(value);
        if value.is_empty() {
            continue;
        }
        match key {
            "name" => fields.name = Some(value),
            "description" => fields.description = Some(value),
            "type" => fields.kind = Some(value),
            "topic" => fields.topic = Some(value),
            "pinned" => fields.pinned = value == "true",
            _ => fields.archived = value == "archived",
        }
    }
    Ok(fields)
}

/// Removes surrounding quotes; double-quoted values also lose their escapes.
fn unquote(value: &str) -> String {
    if let Some(inner) = value
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'))
    {
        return inner.replace("\\\"", "\"").replace("\\\\", "\\");
    }
    if let Some(inner) = value
        .strip_prefix('\'')
        .and_then(|rest| rest.strip_suffix('\''))
    {
        return inner.replace("''", "'");
    }
    value.to_owned()
}

/// Quotes a value for a front matter line.
pub(super) fn quote(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_claude_code_memory_files() {
        let text = "---\nname: user-is-blind\ndescription: uses a screen reader: plain text\nmetadata:\n  type: user\n  originSessionId: abc\n---\n\nBody line.\n";
        let (block, body) = split(text);
        let fields = parse(block.unwrap()).unwrap();
        assert_eq!(fields.name.as_deref(), Some("user-is-blind"));
        assert_eq!(
            fields.description.as_deref(),
            Some("uses a screen reader: plain text")
        );
        assert_eq!(fields.kind.as_deref(), Some("user"));
        assert_eq!(body, "\nBody line.\n");
    }

    #[test]
    fn quoting_round_trips_and_files_without_front_matter_are_all_body() {
        let tricky = "a \"quoted\" \\ value: yes";
        assert_eq!(unquote(&quote(tricky)), tricky);
        assert_eq!(split("plain text"), (None, "plain text"));
    }

    #[test]
    fn only_a_whole_dashes_line_closes_and_a_block_without_fields_is_body() {
        let ruled = "---\n# Title\n----\nLast paragraph.\n";
        assert_eq!(split(ruled), (None, ruled));
        let crlf = "---\r\nname: a\r\n---\r\nBody\r\n";
        let (block, body) = split(crlf);
        assert_eq!(parse(block.unwrap()).unwrap().name.as_deref(), Some("a"));
        assert_eq!(body, "Body\r\n");
        let inner = "---\nname: b\n---\nText\n---\nmore\n";
        assert_eq!(split(inner).1, "Text\n---\nmore\n");
    }

    #[test]
    fn a_block_of_default_values_is_still_front_matter() {
        let text = "---\npinned: false\nstatus: active\n---\nBody\n";
        let (block, body) = split(text);
        assert_eq!(body, "Body\n");
        let fields = parse(block.unwrap()).unwrap();
        assert!(!fields.pinned && !fields.archived);
        let empty = "---\nname:\n---\nBody\n";
        assert_eq!(split(empty).1, "Body\n");
        let unknown = "---\ncolor: red\n---\nBody\n";
        assert_eq!(split(unknown), (None, unknown));
    }

    #[test]
    fn a_repeated_known_key_is_refused_by_name_for_text_and_boolean_keys() {
        assert_eq!(parse("name: a\nname: b\n").unwrap_err(), "name");
        assert_eq!(
            parse("pinned: true\npinned: false\n").unwrap_err(),
            "pinned"
        );
        assert_eq!(parse("status: archived\nstatus:\n").unwrap_err(), "status");
        assert!(parse("color: red\ncolor: blue\n").is_ok());
    }
}
