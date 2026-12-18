//! Which programs `cred exec` refuses: those that would print the secret or run code chosen on
//! the command line (shells, interpreters, environment printers, wrappers and debuggers). It is a
//! speed bump, not a sandbox: an allowed program can still be told to leak; the output mask and
//! the secret log cover the rest.

/// Programs never given a secret, by base name without path, extension or version suffix.
const REFUSED: &[&str] = &[
    // Shells.
    "sh",
    "bash",
    "zsh",
    "dash",
    "ksh",
    "mksh",
    "fish",
    "csh",
    "tcsh",
    "ash",
    "busybox",
    "nu",
    "elvish",
    "xonsh",
    "pwsh",
    "powershell",
    "cmd",
    // Programs that print their environment or their input.
    "env",
    "printenv",
    "echo",
    "printf",
    "cat",
    "tee",
    "xargs",
    "ps",
    "launchctl",
    "jq",
    // Interpreters.
    "python",
    "perl",
    "ruby",
    "irb",
    "node",
    "nodejs",
    "deno",
    "bun",
    "php",
    "lua",
    "luajit",
    "tclsh",
    "wish",
    "osascript",
    "awk",
    "gawk",
    "nawk",
    "mawk",
    "sed",
    "rscript",
    "julia",
    "swift",
    "jshell",
    "expect",
    // Wrappers that run another program.
    "sudo",
    "doas",
    "su",
    "timeout",
    "nice",
    "nohup",
    "caffeinate",
    "time",
    "stdbuf",
    "ionice",
    "chrt",
    "taskset",
    "watch",
    "parallel",
    "find",
    "make",
    "script",
    "unbuffer",
    "screen",
    "tmux",
    "open",
    "command",
    "exec",
    // Debuggers and tracers.
    "lldb",
    "gdb",
    "dtruss",
    "dtrace",
    "strace",
    "ltrace",
];

/// `sshpass` options followed by a value; any other option stands alone.
const SSHPASS_VALUE_OPTIONS: &[&str] = &["-p", "-f", "-d", "-P"];

/// The first program of the command that `cred exec` refuses, looking through `sshpass` to the
/// program it starts; `None` when the command may receive the secret.
#[must_use]
pub fn refused_program(command: &[String]) -> Option<String> {
    let program = command.first()?;
    let name = base_name(program);
    if REFUSED.contains(&name.as_str()) {
        return Some(name);
    }
    if name == "sshpass" {
        return refused_program(after_sshpass_options(&command[1..]));
    }
    None
}

// Skips the options of `sshpass`, so the program it starts is checked too.
fn after_sshpass_options(args: &[String]) -> &[String] {
    let mut index = 0;
    while let Some(arg) = args.get(index) {
        if !arg.starts_with('-') {
            break;
        }
        index += if SSHPASS_VALUE_OPTIONS.contains(&arg.as_str()) {
            2
        } else {
            1
        };
    }
    args.get(index..).unwrap_or(&[])
}

// The program's name without folders, `.exe` or a version suffix, in lowercase.
fn base_name(program: &str) -> String {
    let file = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let lower = file.to_lowercase();
    let without_exe = lower.strip_suffix(".exe").unwrap_or(&lower);
    without_exe
        .trim_end_matches(|c: char| c.is_ascii_digit() || c == '.' || c == '-')
        .to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(parts: &[&str]) -> Option<String> {
        refused_program(
            &parts
                .iter()
                .map(|part| (*part).to_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn shells_interpreters_and_printers_are_refused_by_any_path_or_version() {
        assert_eq!(check(&["sh", "-c", "echo $X"]).as_deref(), Some("sh"));
        assert_eq!(check(&["/bin/BASH"]).as_deref(), Some("bash"));
        assert_eq!(
            check(&["/usr/bin/python3.12", "-c", "x"]).as_deref(),
            Some("python")
        );
        assert_eq!(check(&["printenv", "X"]).as_deref(), Some("printenv"));
        assert_eq!(check(&["C:\\Tools\\pwsh.exe"]).as_deref(), Some("pwsh"));
    }

    #[test]
    fn sshpass_is_looked_through_to_the_program_it_starts() {
        assert_eq!(check(&["sshpass", "-e", "ssh", "root@host", "ls"]), None);
        assert_eq!(check(&["sshpass", "-e", "env"]).as_deref(), Some("env"));
        assert_eq!(
            check(&["sshpass", "-P", "pass:", "-e", "bash"]).as_deref(),
            Some("bash")
        );
        assert_eq!(
            check(&["/opt/homebrew/bin/sshpass", "-v", "sudo", "x"]).as_deref(),
            Some("sudo")
        );
    }

    #[test]
    fn programs_that_use_the_secret_are_allowed() {
        assert_eq!(check(&["psql", "-h", "db", "-c", "select 1"]), None);
        assert_eq!(
            check(&["curl", "-H", "@-", "https://api.example.com"]),
            None
        );
        assert_eq!(check(&["ssh", "host", "bash", "-lc", "uptime"]), None);
        assert_eq!(check(&["s3cmd", "ls"]), None);
        assert_eq!(check(&[]), None);
    }
}
