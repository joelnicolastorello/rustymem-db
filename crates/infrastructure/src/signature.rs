//! Reads the code signature of the running binary with `codesign` on macOS.

use std::process::Command;

use rustymem_application::{BinarySignature, SignatureInspector};

/// Asks `codesign` about the running binary; other systems have nothing to ask.
pub struct CodesignInspector;

impl SignatureInspector for CodesignInspector {
    fn inspect(&self) -> BinarySignature {
        if !cfg!(target_os = "macos") {
            return BinarySignature::NotApplicable;
        }
        let Ok(path) = std::env::current_exe() else {
            return BinarySignature::Unknown;
        };
        match Command::new("codesign").arg("-dvvv").arg(path).output() {
            Ok(output) if output.status.success() => {
                parse_codesign(&String::from_utf8_lossy(&output.stderr))
            }
            _ => BinarySignature::Unknown,
        }
    }
}

/// Reads `codesign -dvvv` output (it goes to standard error): `Signature=adhoc` is ad-hoc,
/// a `TeamIdentifier=` that is set is a team, anything else is unknown.
fn parse_codesign(text: &str) -> BinarySignature {
    let value = |key: &str| {
        text.lines()
            .find_map(|line| line.trim().strip_prefix(key))
            .map(str::trim)
    };
    if value("Signature=") == Some("adhoc") {
        return BinarySignature::AdHoc;
    }
    match value("TeamIdentifier=") {
        Some(team) if !team.is_empty() && team.chars().all(|c| c.is_ascii_alphanumeric()) => {
            BinarySignature::Team(team.to_owned())
        }
        _ => BinarySignature::Unknown,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_team_identifier_is_a_team() {
        let text = "Executable=/x/rustymem\nAuthority=Apple Development: A (B)\nTeamIdentifier=ABCDE12345\n";
        assert_eq!(
            parse_codesign(text),
            BinarySignature::Team("ABCDE12345".to_owned())
        );
    }

    #[test]
    fn adhoc_wins_even_with_no_team() {
        let text = "CodeDirectory v=20400 flags=0x20002(adhoc,linker-signed)\nSignature=adhoc\nTeamIdentifier=not set\n";
        assert_eq!(parse_codesign(text), BinarySignature::AdHoc);
    }

    #[test]
    fn anything_else_is_unknown() {
        assert_eq!(parse_codesign(""), BinarySignature::Unknown);
        assert_eq!(
            parse_codesign("TeamIdentifier=not set\n"),
            BinarySignature::Unknown
        );
        assert_eq!(
            parse_codesign("TeamIdentifier=\n"),
            BinarySignature::Unknown
        );
    }
}
