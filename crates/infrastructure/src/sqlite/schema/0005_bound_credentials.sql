-- From schema 5 a credential can be bound to its host, port and user: only `rustymem ssh` uses
-- its secret (decision 0022). The log also names the two new requests, `ssh` and `unbind`; SQLite
-- cannot change a CHECK, so the log table is rebuilt with its rows.
ALTER TABLE credentials ADD COLUMN bound INTEGER NOT NULL DEFAULT 0 CHECK (bound IN (0, 1));

DROP VIEW credential_rows;

CREATE VIEW credential_rows AS
SELECT c.id, c.name, t.name AS topic, c.kind, c.host, c.port, c.username, c.note, c.has_secret,
    c.created_at, c.updated_at, c.bound
FROM credentials AS c
JOIN topics AS t ON t.id = c.topic_id;

CREATE TABLE secret_uses_next (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    action TEXT NOT NULL CHECK (
        action IN ('reveal', 'exec', 'migrate-export', 'disable-confirm', 'ssh', 'unbind')
    ),
    credential TEXT,
    command TEXT,
    outcome TEXT NOT NULL CHECK (outcome IN ('given', 'approved', 'denied', 'no-prompt'))
) STRICT;

INSERT INTO secret_uses_next (id, at, action, credential, command, outcome)
SELECT id, at, action, credential, command, outcome FROM secret_uses;

DROP TABLE secret_uses;

ALTER TABLE secret_uses_next RENAME TO secret_uses;
