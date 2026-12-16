//! Markdown memory files with a front matter block, as Claude Code auto memory writes them.

mod front_matter;
mod read;
mod write;

/// Reads and writes memory folders.
pub struct MarkdownFiles;
