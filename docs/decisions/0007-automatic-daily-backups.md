# 0007 Automatic daily backups

The database holds the memory of every session, so losing it loses everything. The session start
hook takes one copy per day when `backup-dir` is set; it is off by default because the right
folder depends on the user. `VACUUM INTO` gives a consistent, compact copy without stopping other
sessions. Files are named by UTC date, and only names of that exact shape are ever deleted,
keeping the newest `backup-keep` (30). A failed backup is shown in the index instead of being
hidden on standard error. `rustymem backup FILE` makes a copy on request and never overwrites.
