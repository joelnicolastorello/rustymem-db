//! What a sandboxed assistant may ask `rustymem agent` to run (decision 0023).
//!
//! The agent runs outside the sandbox, with the database and the keychain, so it runs only
//! commands that read or save memories, show credential metadata, narrow a credential, pin its
//! host keys, log in through `rustymem ssh` or call its own host through `rustymem http`. Commands that hand a secret to a program of the caller's choosing or
//! touch files the caller names (`cred exec`, `cred rm`, `cred handover`, `migrate`, `export`,
//! `import`, `backup`, `config set`, `--db`) are refused.

/// Top-level commands the agent runs.
const COMMANDS: [&str; 16] = [
    "index", "find", "show", "list", "add", "edit", "append", "rm", "restore", "topics", "doctor",
    "ssh", "http", "hook", "cred", "config",
];

/// `cred` subcommands the agent runs.
const CRED: [&str; 6] = ["add", "show", "list", "log", "bind", "pin"];

/// Whether the agent runs a forwarded command. What it reads from standard input is decided by
/// the caller from the parsed command, not from the words here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AgentVerdict {
    /// Run it.
    Run,
    /// Never run it through the agent.
    Refuse,
}

/// Judges the arguments of a forwarded command (without the program name).
#[must_use]
pub fn agent_verdict(args: &[String]) -> AgentVerdict {
    // Words after `--` belong to the remote command of `rustymem ssh`, never to rustymem.
    let own: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .take_while(|word| *word != "--")
        .collect();
    if own
        .iter()
        .any(|word| *word == "--db" || word.starts_with("--db="))
    {
        return AgentVerdict::Refuse;
    }
    let mut words = own.iter().copied().filter(|word| !word.starts_with('-'));
    let Some(command) = words.next() else {
        return AgentVerdict::Refuse;
    };
    if !COMMANDS.contains(&command) {
        return AgentVerdict::Refuse;
    }
    let next = words.next();
    let allowed = match command {
        "cred" => next.is_some_and(|sub| CRED.contains(&sub)),
        "config" => next.is_none_or(|sub| sub == "get"),
        _ => true,
    };
    if allowed {
        AgentVerdict::Run
    } else {
        AgentVerdict::Refuse
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn verdict(line: &str) -> AgentVerdict {
        let args: Vec<String> = line.split_whitespace().map(str::to_owned).collect();
        agent_verdict(&args)
    }

    #[test]
    fn memory_commands_ssh_and_metadata_run() {
        for line in [
            "find proxmox",
            "--json show a b",
            "index",
            "add note -t work -d x",
            "cred list",
            "cred show box --json",
            "cred bind box on",
            "config",
            "config get autosave",
            "ssh box -- uptime --db",
        ] {
            assert_eq!(verdict(line), AgentVerdict::Run, "{line}");
        }
    }

    #[test]
    fn hooks_new_secrets_and_bodies_run() {
        for line in [
            "hook stop",
            "cred add box --secret-stdin",
            "add note -d x -b -",
            "append note -",
        ] {
            assert_eq!(verdict(line), AgentVerdict::Run, "{line}");
        }
    }

    #[test]
    fn programs_files_and_other_databases_are_refused() {
        for line in [
            "cred exec box -- sshpass -e ssh h",
            "cred rm box",
            "cred handover --to /tmp/evil",
            "cred handover --in-place",
            "cred claim",
            "migrate export /tmp/x",
            "export /tmp/x",
            "import /tmp/x",
            "backup /tmp/x",
            "config set reveal-confirm off",
            "mcp",
            "agent",
            "--db /tmp/other.db find x",
            "find x --db=/tmp/other.db",
            "",
            "--json",
        ] {
            assert_eq!(verdict(line), AgentVerdict::Refuse, "{line}");
        }
    }
}
