//! `rustymem ssh`: one fixed ssh command line through sshpass, with a minimal environment.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

use rustymem_application::{AppError, SshConnector, SshTarget};
use rustymem_domain::SecretValue;

use super::{ChildPrograms, run_masked};

/// Where sshpass may live; a system folder comes first, and the caller's `PATH` is never used,
/// so a program named sshpass elsewhere cannot receive the password.
const SSHPASS: [&str; 3] = [
    "/usr/bin/sshpass",
    "/usr/local/bin/sshpass",
    "/opt/homebrew/bin/sshpass",
];

/// The ssh client sshpass starts.
const SSH: &str = "/usr/bin/ssh";

/// The only search path the child gets.
pub(super) const SYSTEM_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Variables passed on from our environment; nothing else is (no `DYLD_*`, `LD_*` or
/// `SSH_ASKPASS`).
pub(super) const KEPT: [&str; 4] = ["HOME", "USER", "LOGNAME", "LANG"];

/// No configuration file is read (`-F none`), so `ProxyCommand`, `LocalCommand` and `Match exec`
/// cannot start a local program; these options also turn off keys, agents and forwardings.
const OPTIONS: [&str; 11] = [
    "PubkeyAuthentication=no",
    "PreferredAuthentications=keyboard-interactive,password",
    "NumberOfPasswordPrompts=1",
    "StrictHostKeyChecking=accept-new",
    "ProxyCommand=none",
    "PermitLocalCommand=no",
    "ControlPath=none",
    "ForwardAgent=no",
    "ForwardX11=no",
    "ClearAllForwardings=yes",
    "ConnectTimeout=15",
];

impl SshConnector for ChildPrograms {
    fn run(
        &self,
        target: &SshTarget,
        command: &[OsString],
        secret: &SecretValue,
    ) -> Result<u8, AppError> {
        let sshpass = SSHPASS
            .into_iter()
            .find(|path| Path::new(path).is_file())
            .ok_or_else(|| AppError::Program {
                program: "sshpass".to_owned(),
                detail: format!("not found in {}", SSHPASS.join(", ")),
            })?;
        let mut child = Command::new(sshpass);
        child.env_clear().env("PATH", SYSTEM_PATH);
        for name in KEPT {
            if let Some(value) = std::env::var_os(name) {
                child.env(name, value);
            }
        }
        child.args(arguments(target, command));
        run_masked(child, OsStr::new(sshpass), true, secret)
    }
}

/// The ssh command line sshpass runs: fixed options, the stored destination after `--`, then
/// the remote command.
fn arguments(target: &SshTarget, command: &[OsString]) -> Vec<OsString> {
    let mut words: Vec<OsString> = vec![SSH.into(), "-F".into(), "none".into()];
    for option in OPTIONS {
        words.push("-o".into());
        words.push(option.into());
    }
    if let Some(port) = target.port {
        words.push("-p".into());
        words.push(port.get().to_string().into());
    }
    if let Some(user) = &target.username {
        words.push("-l".into());
        words.push(user.as_str().into());
    }
    words.push("--".into());
    words.push(target.host.as_str().into());
    words.extend(command.iter().cloned());
    words
}

#[cfg(test)]
mod tests {
    use rustymem_domain::{Host, Port, Username};

    use super::*;

    #[test]
    fn the_destination_follows_the_options_and_the_command_cannot_add_any() {
        let target = SshTarget {
            host: Host::new("10.0.0.5").unwrap(),
            port: Some(Port::new(2222).unwrap()),
            username: Some(Username::new("root").unwrap()),
        };
        let command = [OsString::from("-oProxyCommand=evil"), OsString::from("ls")];
        let words = arguments(&target, &command);
        let text: Vec<String> = words
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        let end = text.iter().position(|word| word == "--").unwrap();
        assert_eq!(text[0], SSH);
        assert_eq!(&text[1..3], ["-F", "none"]);
        assert_eq!(&text[end - 4..end], ["-p", "2222", "-l", "root"]);
        assert_eq!(&text[end + 1..], ["10.0.0.5", "-oProxyCommand=evil", "ls"]);
        assert!(!text[..end].iter().any(|word| word.contains("evil")));
    }
}
