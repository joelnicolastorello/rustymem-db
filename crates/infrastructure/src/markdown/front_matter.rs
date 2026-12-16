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

/// Splits a file into its front matter block, when it has one, and its body.
pub(super) fn split(text: &str) -> (Option<&str>, &str) {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let Some(rest) = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))
    else {
        return (None, text);
    };
    match rest.find("\n---") {
        Some(end) => {
            let after = rest.get(end + 4..).unwrap_or_default();
            let body = after.split_once('\n').map_or("", |(_, body)| body);
            (rest.get(..end), body)
        }
        None => (None, text),
    }
}

/// Reads `key: value` lines at any indentation; the first value of a key wins.
pub(super) fn parse(block: &str) -> FrontMatter {
    let mut fields = FrontMatter::default();
    for line in block.lines() {
        let Some((key, value)) = line.trim().split_once(':') else {
            continue;
        };
        let value = unquote(value.trim());
        if value.is_empty() {
            continue;
        }
        match key.trim() {
            "name" => fill(&mut fields.name, value),
            "description" => fill(&mut fields.description, value),
            "type" => fill(&mut fields.kind, value),
            "topic" => fill(&mut fields.topic, value),
            "pinned" => fields.pinned = value == "true",
            "status" => fields.archived = value == "archived",
            _ => {}
        }
    }
    fields
}

/// Sets a field only when it is still empty.
fn fill(field: &mut Option<String>, value: String) {
    field.get_or_insert(value);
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
        let fields = parse(block.unwrap());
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
}
