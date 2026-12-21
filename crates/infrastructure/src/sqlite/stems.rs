//! The SQL function `rustymem_stems`, which the triggers of `memory_stems` call (decision 0030).

use rusqlite::Connection;
use rusqlite::functions::FunctionFlags;
use rustymem_application::AppError;

use super::storage;
use crate::stemmer::stem_text;

/// Registers `rustymem_stems(text)` on a connection: the stems of the text's words, or NULL.
pub(super) fn register(connection: &Connection) -> Result<(), AppError> {
    let flags = FunctionFlags::SQLITE_UTF8
        | FunctionFlags::SQLITE_DETERMINISTIC
        | FunctionFlags::SQLITE_INNOCUOUS;
    connection
        .create_scalar_function("rustymem_stems", 1, flags, |context| {
            let text: Option<String> = context.get(0)?;
            Ok(text.map(|text| stem_text(&text)))
        })
        .map_err(storage)
}
