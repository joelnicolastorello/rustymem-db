-- From schema 6 the log also names `handover`: a build giving every secret to the build that
-- replaces it (decision 0024). SQLite cannot change a CHECK, so the log table is rebuilt.
CREATE TABLE secret_uses_next (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    action TEXT NOT NULL CHECK (
        action IN (
            'reveal', 'exec', 'migrate-export', 'disable-confirm', 'ssh', 'unbind', 'handover'
        )
    ),
    credential TEXT,
    command TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('given', 'approved', 'denied', 'no-prompt'))
) STRICT;

INSERT INTO secret_uses_next (id, at, action, credential, command, outcome)
SELECT id, at, action, credential, command, outcome FROM secret_uses;

DROP TABLE secret_uses;

ALTER TABLE secret_uses_next RENAME TO secret_uses;
