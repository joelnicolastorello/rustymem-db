# 0008 Import keeps stored memories

Importing a folder again used to replace every memory with the same name, losing the edits made
since. Import now keeps stored memories and replaces them only with `--replace`; the report counts
added, replaced, kept and skipped files. Export writes only into a new or empty folder, so files
of an older export never mix with a new one.
