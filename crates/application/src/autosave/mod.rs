//! Autosave use cases run by the assistant hooks.

mod observe;
mod prune;

pub use observe::{ObserveStop, StopInput};
pub use prune::PruneSessions;
