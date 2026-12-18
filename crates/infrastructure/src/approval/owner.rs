//! The owner prompt on macOS: Touch ID, or the login password when there is no finger, drawn by
//! the system. Neither an assistant nor someone without the owner's finger or password can answer
//! it, and it cannot be clicked through.

use std::sync::mpsc;
use std::time::Duration;

use robius_authentication::{
    AndroidText, BiometricStrength, Context, PolicyBuilder, Text, WindowsText,
};
use rustymem_application::Approval;

/// Asks the owner; `None` when the system cannot ask (no window session, as over SSH).
pub(super) fn ask(reason: &str, limit: Duration) -> Option<Approval> {
    let policy = PolicyBuilder::new()
        .biometrics(Some(BiometricStrength::Strong))
        .password(true)
        .build()?;
    let text = Text {
        android: AndroidText {
            title: reason,
            subtitle: None,
            description: None,
        },
        apple: reason,
        windows: WindowsText::new_truncated(reason, reason),
    };
    let (sender, receiver) = mpsc::channel();
    let started = Context::new(()).authenticate(text, &policy, move |result| {
        // After a timeout nobody waits for the answer, so a failed send is expected.
        sender.send(result.is_ok()).ok();
    });
    if started.is_err() {
        return None;
    }
    Some(match receiver.recv_timeout(limit) {
        Ok(true) => Approval::Granted,
        Ok(false) | Err(_) => Approval::Denied,
    })
}
