//! Hides a secret in a stream of output: every place where it appears is replaced by a mask, even
//! when it arrives split across reads.

use zeroize::Zeroizing;

/// What stands in the output where the secret was.
pub(super) const MASK: &[u8] = b"********";
/// Shorter secrets are not masked: hiding every match of a few characters would garble output.
const SHORTEST_MASKED: usize = 4;

/// Replaces the secret in the bytes that pass through it.
pub(super) struct Masker {
    secret: Zeroizing<Vec<u8>>,
    held: Zeroizing<Vec<u8>>,
}

impl Masker {
    /// A masker for one secret.
    pub(super) fn new(secret: &[u8]) -> Self {
        Self {
            secret: Zeroizing::new(secret.to_vec()),
            held: Zeroizing::new(Vec::new()),
        }
    }

    /// The bytes safe to print after this chunk; a tail that could start the secret waits for
    /// the next chunk.
    pub(super) fn push(&mut self, chunk: &[u8]) -> Vec<u8> {
        self.held.extend_from_slice(chunk);
        if self.secret.len() < SHORTEST_MASKED {
            return std::mem::take(&mut *self.held);
        }
        let mut out = Vec::with_capacity(self.held.len());
        let mut start = 0;
        while let Some(found) = find(&self.held[start..], &self.secret) {
            out.extend_from_slice(&self.held[start..start + found]);
            out.extend_from_slice(MASK);
            start += found + self.secret.len();
        }
        let rest = &self.held[start..];
        let keep = partial_tail(rest, &self.secret);
        out.extend_from_slice(&rest[..rest.len() - keep]);
        self.held = Zeroizing::new(rest[rest.len() - keep..].to_vec());
        out
    }

    /// What is still held when the stream ends; it cannot be the whole secret.
    pub(super) fn finish(&mut self) -> Vec<u8> {
        std::mem::take(&mut *self.held)
    }
}

// Where the secret first appears in the bytes.
fn find(bytes: &[u8], secret: &[u8]) -> Option<usize> {
    bytes
        .windows(secret.len())
        .position(|window| window == secret)
}

// The length of the longest end of the bytes that is a beginning of the secret.
fn partial_tail(bytes: &[u8], secret: &[u8]) -> usize {
    let longest = bytes.len().min(secret.len() - 1);
    (1..=longest)
        .rev()
        .find(|&length| bytes.ends_with(&secret[..length]))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn masked(secret: &str, chunks: &[&str]) -> String {
        let mut masker = Masker::new(secret.as_bytes());
        let mut out = Vec::new();
        for chunk in chunks {
            out.extend(masker.push(chunk.as_bytes()));
        }
        out.extend(masker.finish());
        String::from_utf8(out).unwrap()
    }

    #[test]
    fn the_secret_is_hidden_wherever_it_appears() {
        assert_eq!(
            masked("s3cret", &["a s3cret b s3crets3cret"]),
            "a ******** b ****************"
        );
        assert_eq!(masked("s3cret", &["no secret here"]), "no secret here");
    }

    #[test]
    fn a_secret_split_across_chunks_is_still_hidden() {
        assert_eq!(masked("s3cret", &["x s3", "cr", "et y"]), "x ******** y");
        assert_eq!(masked("s3cret", &["x s3c", "rap"]), "x s3crap");
        assert_eq!(masked("s3cret", &["ends with s3cr"]), "ends with s3cr");
    }

    #[test]
    fn a_tail_that_cannot_start_the_secret_is_not_held() {
        let mut masker = Masker::new(b"s3cret");
        assert_eq!(masker.push(b"prompt: "), b"prompt: ");
        assert_eq!(masker.push(b"s3"), b"");
        assert_eq!(masker.finish(), b"s3");
    }

    #[test]
    fn very_short_secrets_pass_unmasked() {
        assert_eq!(masked("abc", &["abc abc"]), "abc abc");
    }
}
