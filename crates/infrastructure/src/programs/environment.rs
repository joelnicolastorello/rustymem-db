//! The minimal environment of the programs rustymem starts with a secret (curl, ssh,
//! ssh-keyscan, the handover receiver): a fixed search path and a short list of variables taken
//! from ours; nothing else is passed on (no `DYLD_*`, `LD_*`, `DISPLAY` or the caller's
//! `SSH_ASKPASS`).

use std::ffi::OsString;
use std::process::Command;

/// The only search path a child gets on Unix.
const UNIX_PATH: &str = "/usr/bin:/bin:/usr/sbin:/sbin";

/// Variables passed on from our environment on Unix.
const UNIX_KEPT: [&str; 4] = ["HOME", "USER", "LOGNAME", "LANG"];

/// The Windows folder when `SystemRoot` is missing.
const WINDOWS_ROOT: &str = r"C:\Windows";

/// Variables passed on from our environment on Windows: without `SystemRoot` Winsock does not
/// start, so curl cannot resolve a host name.
const WINDOWS_KEPT: [&str; 8] = [
    "SystemRoot",
    "SystemDrive",
    "WINDIR",
    "TEMP",
    "TMP",
    "USERPROFILE",
    "APPDATA",
    "LOCALAPPDATA",
];

/// Clears the child's environment and gives it only the minimal one of this system.
pub(crate) fn set_minimal(command: &mut Command) {
    command.env_clear();
    let lookup = |name: &str| std::env::var_os(name);
    let variables = if cfg!(windows) {
        windows_variables(lookup)
    } else {
        unix_variables(lookup)
    };
    command.envs(variables);
}

/// Unix: the fixed `PATH` and the kept variables that are set.
fn unix_variables(lookup: impl Fn(&str) -> Option<OsString>) -> Vec<(&'static str, OsString)> {
    let mut variables = vec![("PATH", OsString::from(UNIX_PATH))];
    variables.extend(kept(&UNIX_KEPT, lookup));
    variables
}

/// Windows: `PATH` is `System32` under `SystemRoot` (or `C:\Windows`), and the kept variables.
fn windows_variables(lookup: impl Fn(&str) -> Option<OsString>) -> Vec<(&'static str, OsString)> {
    let mut path = lookup("SystemRoot")
        .filter(|root| !root.is_empty())
        .unwrap_or_else(|| OsString::from(WINDOWS_ROOT));
    path.push(r"\System32");
    let mut variables = vec![("PATH", path)];
    variables.extend(kept(&WINDOWS_KEPT, lookup));
    variables
}

/// The listed variables that have a value, in list order.
fn kept(
    names: &[&'static str],
    lookup: impl Fn(&str) -> Option<OsString>,
) -> Vec<(&'static str, OsString)> {
    names
        .iter()
        .filter_map(|name| lookup(name).map(|value| (*name, value)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn from(pairs: &[(&str, &str)]) -> impl Fn(&str) -> Option<OsString> {
        let pairs: Vec<(String, String)> = pairs
            .iter()
            .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
            .collect();
        move |name| {
            pairs
                .iter()
                .find(|(key, _)| key == name)
                .map(|(_, value)| OsString::from(value))
        }
    }

    fn names(variables: &[(&'static str, OsString)]) -> Vec<&'static str> {
        variables.iter().map(|(name, _)| *name).collect()
    }

    #[test]
    fn unix_keeps_its_list_with_the_system_path_and_drops_the_rest() {
        let lookup = from(&[
            ("HOME", "/home/a"),
            ("LANG", "C"),
            ("PATH", "/tmp/evil"),
            ("LD_PRELOAD", "x.so"),
        ]);
        let variables = unix_variables(lookup);
        assert_eq!(names(&variables), ["PATH", "HOME", "LANG"]);
        assert_eq!(variables[0].1, UNIX_PATH);
    }

    #[test]
    fn windows_keeps_what_winsock_and_curl_need_and_takes_path_from_system_root() {
        let mut pairs: Vec<(&str, &str)> =
            WINDOWS_KEPT[1..].iter().map(|name| (*name, "v")).collect();
        pairs.extend([
            ("SystemRoot", r"D:\Win"),
            ("PATH", r"C:\evil"),
            ("HOME", "h"),
        ]);
        let variables = windows_variables(from(&pairs));
        let mut expected = vec!["PATH"];
        expected.extend(WINDOWS_KEPT);
        assert_eq!(names(&variables), expected);
        assert_eq!(variables[0].1, r"D:\Win\System32");
    }

    #[test]
    fn windows_without_system_root_uses_the_default_folder() {
        let variables = windows_variables(from(&[("TEMP", r"C:\t")]));
        assert_eq!(names(&variables), ["PATH", "TEMP"]);
        assert_eq!(variables[0].1, r"C:\Windows\System32");
    }
}
