-- One row per request for secrets: what asked, for which credential and command, and how it
-- ended. It never holds a secret.
CREATE TABLE secret_uses (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('reveal', 'exec', 'migrate-export', 'disable-confirm')),
    credential TEXT,
    command TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('given', 'approved', 'denied', 'no-prompt'))
);
