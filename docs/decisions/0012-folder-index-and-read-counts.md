# 0012 Folder index and read counts

The index said nothing about where the session started, and nothing told which memories were
never used.

The `SessionStart` hook JSON carries `cwd`. The domain matches it to at most one topic: each path
component is lowercased and split into words on every character that is not a letter or a digit;
a topic matches when its name equals a whole component or one of its words, and the deepest such
component wins (`.../blindtext-deepseek` gives `blindtext`). Only topics that hold something are
considered. The index then gets a line `Here (topic): name, name, ...` after the pinned lines and
before the topics: the active memories of the topic, newest update first, then its credentials as
`cred name`. It has the lowest priority (decision 0006): it shows only when no topic line was cut,
in the room that is left, losing names from the end (`...`) and then disappearing. `rustymem
index --here PATH` prints the index as seen from a folder; without it there is no such line.

Schema 2 adds `read_count` and `last_read_at` to memories. Only `show` counts a read, once for
each memory it prints; `find`, `list`, `index` and exports do not, because they show descriptions,
not what the memory says. The full-text trigger now fires only when an indexed column changes, so
a read does not rebuild the search entry. `list --unused [--days N]` (1 to 3650, default 60)
lists active, unpinned memories by last read, or last update when never read, oldest first.

`doctor` also warns when the index uses 90 % or more of its budget and when backups are on but
the newest daily backup is more than two days old (or there is none).

Trade-off: a memory read through `find` descriptions alone never counts as used.
