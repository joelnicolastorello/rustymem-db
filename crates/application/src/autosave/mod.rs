//! Autosave use cases run by the assistant hooks.

mod observe;
mod prune;

pub use observe::{ObserveInput, ObserveTranscript};
pub use prune::PruneSessions;
