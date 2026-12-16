# 0002 SQLite with FTS5

One file, no server, works on every platform, bundled so no system library is needed. FTS5 with
`unicode61 remove_diacritics 2` gives ranked, accent-insensitive search. One `memories` table
with a topic key instead of one table per topic: new topics need no schema change.
User words are always quoted prefix terms, so search text is never parsed as FTS syntax.
