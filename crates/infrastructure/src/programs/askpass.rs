//! The password channel of `rustymem ssh` (decision 0025): ssh starts rustymem again as its
//! `SSH_ASKPASS`; that copy asks this process over a private socket, which answers one password
//! prompt once and then closes. The password is never in a variable, an argument or a pipe of
//! another program, and the one-time token in ssh's environment is worthless after that answer.

use std::ffi::OsString;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;

use rustymem_application::AppError;
use rustymem_domain::SecretValue;
use tempfile::TempDir;
use zeroize::Zeroizing;

/// The socket the askpass copy connects to.
pub const ASKPASS_SOCKET_VARIABLE: &str = "RUSTYMEM_ASKPASS_SOCKET";
/// The one-time token the askpass copy sends first.
const TOKEN_VARIABLE: &str = "RUSTYMEM_ASKPASS_TOKEN";
/// Connections served before the channel gives up, answered or not.
const MOST_CONNECTIONS: usize = 4;
/// How long one connection may take to send its request.
const READ_LIMIT: Duration = Duration::from_secs(5);
/// The longest request read: the token, a newline and a prompt.
const MOST_REQUEST_BYTES: u64 = 4096;

/// A private folder with the socket, served by a thread of this process.
pub(super) struct AskpassChannel {
    folder: TempDir,
    token: String,
}

impl AskpassChannel {
    /// Opens the socket in a new folder only the user can enter and serves it on a thread.
    pub(super) fn open(secret: &SecretValue) -> Result<Self, AppError> {
        let failed = |error: std::io::Error| AppError::Program {
            program: "ssh".to_owned(),
            detail: error.to_string(),
        };
        let folder = tempfile::Builder::new()
            .prefix("rustymem-askpass-")
            .tempdir()
            .map_err(failed)?;
        let listener = UnixListener::bind(socket_in(folder.path())).map_err(failed)?;
        let token = new_token()?;
        let expected = token.clone();
        let answer = Zeroizing::new(secret.expose().to_owned());
        std::thread::spawn(move || serve(&listener, &expected, &answer));
        Ok(Self { folder, token })
    }

    /// The variables ssh needs to use this channel: rustymem itself as askpass, always.
    pub(super) fn variables(&self) -> Result<[(&'static str, OsString); 4], AppError> {
        let binary = std::env::current_exe().map_err(|error| AppError::Program {
            program: "ssh".to_owned(),
            detail: error.to_string(),
        })?;
        Ok([
            ("SSH_ASKPASS", binary.into_os_string()),
            ("SSH_ASKPASS_REQUIRE", "force".into()),
            (
                ASKPASS_SOCKET_VARIABLE,
                socket_in(self.folder.path()).into_os_string(),
            ),
            (TOKEN_VARIABLE, self.token.clone().into()),
        ])
    }
}

// The socket's path inside the private folder.
fn socket_in(folder: &Path) -> PathBuf {
    folder.join("askpass.sock")
}

// 32 random bytes as hexadecimal.
fn new_token() -> Result<String, AppError> {
    let mut bytes = [0_u8; 32];
    getrandom::fill(&mut bytes).map_err(|error| AppError::Program {
        program: "ssh".to_owned(),
        detail: error.to_string(),
    })?;
    Ok(crate::integrity::hex(&bytes))
}

// Answers the first password prompt that carries the token, then stops listening.
fn serve(listener: &UnixListener, token: &str, answer: &str) {
    for stream in listener.incoming().take(MOST_CONNECTIONS) {
        let Ok(mut stream) = stream else { continue };
        if let Some(prompt) = request(&stream, token)
            && is_password_prompt(&prompt)
        {
            let line = Zeroizing::new(format!("{answer}\n"));
            stream.write_all(line.as_bytes()).ok();
            return;
        }
    }
}

// The prompt of a request whose token matches.
fn request(stream: &UnixStream, token: &str) -> Option<String> {
    stream.set_read_timeout(Some(READ_LIMIT)).ok()?;
    let mut reader = BufReader::new(stream.take(MOST_REQUEST_BYTES));
    let mut sent = String::new();
    reader.read_line(&mut sent).ok()?;
    if sent.trim_end() != token {
        return None;
    }
    let mut prompt = String::new();
    reader.read_line(&mut prompt).ok()?;
    Some(prompt)
}

/// Whether ssh asks for the login password: never a host key question, a key passphrase or a
/// one-time code.
fn is_password_prompt(prompt: &str) -> bool {
    let lower = prompt.to_lowercase();
    lower.contains("password") && !lower.contains("passphrase") && !lower.contains("new password")
}

/// When rustymem runs as ssh's askpass (the socket variable is set and the only argument is the
/// prompt), asks the channel and prints the answer; otherwise `None`.
#[must_use]
pub fn answer_askpass(args: &[OsString]) -> Option<ExitCode> {
    let socket = std::env::var_os(ASKPASS_SOCKET_VARIABLE)?;
    let [_, prompt] = args else {
        return None;
    };
    let token = std::env::var(TOKEN_VARIABLE).unwrap_or_default();
    Some(ask(Path::new(&socket), &token, &prompt.to_string_lossy()))
}

// Sends the token and prompt and prints the answer for ssh; no answer is a failure.
fn ask(socket: &Path, token: &str, prompt: &str) -> ExitCode {
    let flat = prompt.replace(['\n', '\r'], " ");
    let Ok(mut stream) = UnixStream::connect(socket) else {
        return ExitCode::FAILURE;
    };
    if stream
        .write_all(format!("{token}\n{flat}\n").as_bytes())
        .is_err()
    {
        return ExitCode::FAILURE;
    }
    let mut answer = Zeroizing::new(String::new());
    if stream.read_to_string(&mut answer).is_err() || answer.is_empty() {
        return ExitCode::FAILURE;
    }
    let mut out = std::io::stdout();
    if out.write_all(answer.as_bytes()).is_err() || out.flush().is_err() {
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_login_password_prompts_are_answered() {
        assert!(is_password_prompt("root@10.0.0.5's password: "));
        assert!(is_password_prompt("(root@box) Password: "));
        assert!(!is_password_prompt(
            "Are you sure you want to continue connecting (yes/no/[fingerprint])?"
        ));
        assert!(!is_password_prompt("Enter passphrase for key '/x': "));
        assert!(!is_password_prompt("Verification code: "));
        assert!(!is_password_prompt("New password: "));
    }

    #[test]
    fn the_channel_answers_the_token_once_and_nobody_else() {
        let channel = AskpassChannel::open(&SecretValue::new("s3cret").unwrap()).unwrap();
        let socket = socket_in(channel.folder.path());
        let reply = |token: &str, prompt: &str| {
            let mut stream = UnixStream::connect(&socket).unwrap();
            stream
                .write_all(format!("{token}\n{prompt}\n").as_bytes())
                .unwrap();
            // Linux resets a connection closed with unread input: that is no answer too.
            let mut answer = String::new();
            if stream.read_to_string(&mut answer).is_err() {
                answer.clear();
            }
            answer
        };
        assert_eq!(reply("wrong", "root@box's password: "), "");
        assert_eq!(reply(&channel.token, "Are you sure (yes/no)?"), "");
        assert_eq!(reply(&channel.token, "root@box's password: "), "s3cret\n");
        assert!(
            UnixStream::connect(&socket).is_err() || reply(&channel.token, "password:").is_empty()
        );
    }
}
