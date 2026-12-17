//! Reads shell commands word by word, only to classify them for the autosave reminder; it is a
//! heuristic, not a shell parser.

const PROGRAM_NAMES: [&str; 2] = ["rustymem", "rustymem.exe"];
const SEGMENT_BREAKS: [char; 7] = ['\n', ';', '&', '|', '(', ')', '`'];
const READ_ONLY: [&str; 39] = [
    "ls",
    "cat",
    "head",
    "tail",
    "less",
    "wc",
    "rg",
    "grep",
    "find",
    "fd",
    "pwd",
    "echo",
    "printf",
    "stat",
    "file",
    "du",
    "df",
    "ps",
    "which",
    "type",
    "date",
    "uname",
    "whoami",
    "env",
    "tree",
    "jq",
    "sort",
    "uniq",
    "cut",
    "tr",
    "diff",
    "cmp",
    "shasum",
    "sha256sum",
    "strings",
    "cd",
    "true",
    "test",
    "sleep",
];
const GIT_READS: [&str; 8] = [
    "status",
    "log",
    "diff",
    "show",
    "rev-parse",
    "ls-files",
    "blame",
    "describe",
];
const FIND_WRITES: [&str; 5] = ["-delete", "-exec", "-execdir", "-ok", "-okdir"];

/// Whether a shell command runs `rustymem` with a subcommand that saves knowledge.
pub(crate) fn is_memory_save(command: &str) -> bool {
    command.split(SEGMENT_BREAKS).any(segment_saves)
}

/// Whether a shell command only looks at things: no heredoc, no output to a file and every
/// program a known reader (`git` and `rustymem` only with a reading subcommand).
pub(crate) fn is_read_only(command: &str) -> bool {
    if command.contains("<<") || redirects_to_file(command) {
        return false;
    }
    command
        .split(SEGMENT_BREAKS)
        .all(|segment| segment_reads(&words(segment)))
}

/// The words of a simple command without quotes and leading `NAME=value` assignments.
fn words(segment: &str) -> Vec<&str> {
    segment
        .split_whitespace()
        .map(|word| word.trim_matches(['"', '\'']))
        .filter(|word| !word.is_empty())
        .skip_while(|word| is_assignment(word))
        .collect()
}

/// The program name of a word, without its folder.
fn base_name(program: &str) -> &str {
    program.rsplit(['/', '\\']).next().unwrap_or(program)
}

/// Whether one simple command is `rustymem` saving: `add`, `append`, `edit`, `cred add`, or
/// `import` without `--dry-run`; reads, removals and settings do not count.
fn segment_saves(segment: &str) -> bool {
    let words = words(segment);
    let Some((program, arguments)) = words.split_first() else {
        return false;
    };
    if !PROGRAM_NAMES.contains(&base_name(program)) {
        return false;
    }
    match skip_global_options(arguments).split_first() {
        Some((&("add" | "append" | "edit"), _)) => true,
        Some((&"import", options)) => !options.contains(&"--dry-run"),
        Some((&"cred", options)) => options.first() == Some(&"add"),
        _ => false,
    }
}

/// Whether the command writes with `>` or `>>` to anything but `/dev/null` or a descriptor.
fn redirects_to_file(command: &str) -> bool {
    let mut rest = command;
    while let Some((_, after)) = rest.split_once('>') {
        let after = after.trim_start_matches('>');
        let target = after
            .split_whitespace()
            .next()
            .unwrap_or_default()
            .trim_matches(['"', '\'']);
        let descriptor = target
            .strip_prefix('&')
            .and_then(|digit| digit.chars().next())
            .is_some_and(|c| c.is_ascii_digit() || c == '-');
        if !descriptor && target != "/dev/null" {
            return true;
        }
        rest = after;
    }
    false
}

/// Whether one simple command, already split into words, only reads.
fn segment_reads(words: &[&str]) -> bool {
    let Some((program, arguments)) = words.split_first() else {
        return true;
    };
    if program.starts_with(|c: char| c.is_ascii_digit() || c == '>' || c == '<') {
        return true;
    }
    match base_name(program) {
        "git" => arguments.first().is_some_and(|sub| GIT_READS.contains(sub)),
        "find" => !arguments.iter().any(|word| FIND_WRITES.contains(word)),
        name if PROGRAM_NAMES.contains(&name) => rustymem_reads(skip_global_options(arguments)),
        name => READ_ONLY.contains(&name),
    }
}

/// Whether the `rustymem` arguments are a command that does not write.
fn rustymem_reads(arguments: &[&str]) -> bool {
    match arguments.split_first() {
        Some((&("find" | "show" | "list" | "index" | "topics" | "doctor"), _)) => true,
        Some((&"cred", options)) => matches!(options.first(), Some(&("list" | "show"))),
        Some((&"config", options)) => options.is_empty() || options.first() == Some(&"get"),
        _ => false,
    }
}

/// Drops `--json` and `--db FILE` from the front of the arguments.
fn skip_global_options<'a, 'b>(mut arguments: &'b [&'a str]) -> &'b [&'a str] {
    loop {
        arguments = match arguments {
            [first, rest @ ..] if *first == "--json" || first.starts_with("--db=") => rest,
            [first, _, rest @ ..] if *first == "--db" => rest,
            _ => return arguments,
        };
    }
}

/// Whether a word is an environment assignment such as `NAME=value`.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_')
            && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_count_as_saves() {
        for command in [
            "rustymem add x -t y -d z",
            "cd /tmp && ~/.local/bin/rustymem append x 'more'",
            "printf '%s' \"$S\" | rustymem cred add box --secret-stdin",
            "RUSTYMEM_DB=/tmp/x.db rustymem --json edit x -d y",
            "rustymem --db /tmp/x.db import ./memory",
            "\"${CLAUDE_PLUGIN_ROOT}/bin/rustymem\" add x -t y -d z",
            "rustymem add x -t t -d d -b - <<'EOF'\nbody\nEOF",
        ] {
            assert!(is_memory_save(command), "{command}");
        }
    }

    #[test]
    fn reads_and_other_programs_do_not_count_as_saves() {
        for command in [
            "rustymem find ssh",
            "echo rustymem add x",
            "sshpass -p \"$(rustymem cred show wsus --reveal)\" ssh root@10.0.0.1",
            "SSHPASS=\"$(rustymem cred show wsus --reveal)\" sshpass -e ssh root@h",
            "rustymem cred list",
            "rustymem import ./memory --dry-run",
            "rustymem rm old-note",
            "rustymem",
        ] {
            assert!(!is_memory_save(command), "{command}");
        }
    }

    #[test]
    fn looking_commands_are_read_only() {
        for command in [
            "ls -la",
            "git status",
            "git log --oneline | head -5",
            "rustymem find x",
            "rustymem --json cred show box",
            "rustymem config",
            "rustymem config get autosave",
            "ls 2>&1 | head",
            "cat a >/dev/null 2>/dev/null",
            "ls &>/dev/null",
            "cd /tmp && FOO=1 rg x . | wc -l",
            "echo $(date)",
        ] {
            assert!(is_read_only(command), "{command}");
        }
    }

    #[test]
    fn changing_commands_are_not_read_only() {
        for command in [
            "cat a > b",
            "echo x >> log",
            "cargo build",
            "cat <<'EOF'\nx\nEOF",
            "find . -delete",
            "find . -name x -exec rm {} +",
            "git commit -m x",
            "git",
            "rustymem add x -t y -d z",
            "rustymem config set autosave off",
            "rustymem cred add box",
            "sed -i s/a/b/ f",
            "ls && rm x",
            "echo $(rm x)",
        ] {
            assert!(!is_read_only(command), "{command}");
        }
    }
}
