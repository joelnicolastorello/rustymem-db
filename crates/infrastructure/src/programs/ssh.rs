//! `rustymem ssh`: one fixed ssh command line with a minimal environment; the password reaches
//! ssh through rustymem's own askpass channel, and pinned host keys are the only ones accepted.

use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::process::Command;

use rustymem_application::{AppError, SshConnector, SshTarget};
use rustymem_domain::SecretValue;
use tempfile::NamedTempFile;

use super::askpass::AskpassChannel;
use super::{ChildPrograms, KEPT, SYSTEM_PATH, run_masked};

/// The system ssh client; the caller's `PATH` is never used, so a program named ssh elsewhere
/// cannot receive the password.
const SSH: &str = "/usr/bin/ssh";

/// No configuration file is read (`-F none`), so `ProxyCommand`, `LocalCommand` and `Match exec`
/// cannot start a local program; these options also turn off keys, agents and forwardings.
const OPTIONS: [&str; 10] = [
    "PubkeyAuthentication=no",
    "PreferredAuthentications=keyboard-interactive,password",
    "NumberOfPasswordPrompts=1",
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
        let failed = |error: std::io::Error| AppError::Program {
            program: "ssh".to_owned(),
            detail: error.to_string(),
        };
        let known = known_hosts(target).map_err(failed)?;
        let channel = AskpassChannel::open(secret)?;
        let mut child = Command::new(SSH);
        child.env_clear().env("PATH", SYSTEM_PATH);
        for name in KEPT {
            if let Some(value) = std::env::var_os(name) {
                child.env(name, value);
            }
        }
        child.envs(channel.variables()?);
        child.args(arguments(
            target,
            known.as_ref().map(NamedTempFile::path),
            command,
        ));
        let code = run_masked(child, OsStr::new(SSH), None, secret);
        drop(channel);
        code
    }
}

/// A private known-hosts file with only the pinned keys, when the credential has any.
fn known_hosts(target: &SshTarget) -> std::io::Result<Option<NamedTempFile>> {
    let Some(keys) = &target.host_keys else {
        return Ok(None);
    };
    let name = match target.port {
        Some(port) if port.get() != 22 => format!("[{}]:{}", target.host.as_str(), port.get()),
        _ => target.host.as_str().to_owned(),
    };
    let mut file = NamedTempFile::with_prefix("rustymem-known-hosts-")?;
    for key in keys.keys() {
        std::io::Write::write_all(&mut file, format!("{name} {key}\n").as_bytes())?;
    }
    Ok(Some(file))
}

/// The ssh command line: fixed options, the host-key rule, the stored destination after `--`,
/// then the remote command. With pinned keys only they are accepted; otherwise a new host is
/// learned once into the user's known hosts and a changed key is refused.
fn arguments(target: &SshTarget, pinned: Option<&Path>, command: &[OsString]) -> Vec<OsString> {
    let mut words: Vec<OsString> = vec!["-F".into(), "none".into()];
    let mut options: Vec<OsString> = OPTIONS.iter().map(OsString::from).collect();
    if let Some(file) = pinned {
        let mut user_file = OsString::from("UserKnownHostsFile=");
        user_file.push(file);
        options.extend([
            "StrictHostKeyChecking=yes".into(),
            user_file,
            "GlobalKnownHostsFile=/dev/null".into(),
            "CheckHostIP=no".into(),
            "UpdateHostKeys=no".into(),
        ]);
    } else {
        options.push("StrictHostKeyChecking=accept-new".into());
    }
    for option in options {
        words.push("-o".into());
        words.push(option);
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
    use rustymem_domain::{Host, HostKeys, Port, Username};

    use super::*;

    #[test]
    fn the_destination_follows_the_options_and_the_command_cannot_add_any() {
        let target = SshTarget {
            host: Host::new("10.0.0.5").unwrap(),
            port: Some(Port::new(2222).unwrap()),
            username: Some(Username::new("root").unwrap()),
            host_keys: None,
        };
        let command = [OsString::from("-oProxyCommand=evil"), OsString::from("ls")];
        let words = arguments(&target, None, &command);
        let text: Vec<String> = words
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        let end = text.iter().position(|word| word == "--").unwrap();
        assert_eq!(&text[0..2], ["-F", "none"]);
        assert!(text.contains(&"StrictHostKeyChecking=accept-new".to_owned()));
        assert_eq!(&text[end - 4..end], ["-p", "2222", "-l", "root"]);
        assert_eq!(&text[end + 1..], ["10.0.0.5", "-oProxyCommand=evil", "ls"]);
        assert!(!text[..end].iter().any(|word| word.contains("evil")));
    }

    #[test]
    fn pinned_keys_are_the_only_ones_accepted() {
        let target = SshTarget {
            host: Host::new("box.lan").unwrap(),
            port: Some(Port::new(2222).unwrap()),
            username: None,
            host_keys: Some(HostKeys::parse("ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f").unwrap()),
        };
        let file = known_hosts(&target).unwrap().unwrap();
        let text = std::fs::read_to_string(file.path()).unwrap();
        assert_eq!(
            text,
            "[box.lan]:2222 ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIAABAgMEBQYHCAkKCwwNDg8QERITFBUWFxgZGhscHR4f\n"
        );
        let words = arguments(&target, Some(file.path()), &[OsString::from("ls")]);
        let text: Vec<String> = words
            .iter()
            .map(|word| word.to_string_lossy().into_owned())
            .collect();
        assert!(text.contains(&"StrictHostKeyChecking=yes".to_owned()));
        assert!(text.contains(&"GlobalKnownHostsFile=/dev/null".to_owned()));
        assert!(!text.iter().any(|word| word.contains("accept-new")));
    }
}
