-- From schema 7 (decision 0025): credentials can pin their ssh host keys; one approval can cover
-- later uses of a credential for `approval-window` minutes (`approval_grants`); the log names the
-- new requests and outcome, and each row carries a seal chained to the one before it. SQLite
-- cannot change a CHECK, so the log table is rebuilt with its rows (old rows have no seal).
ALTER TABLE credentials ADD COLUMN host_keys TEXT;

DROP VIEW credential_rows;

CREATE VIEW credential_rows AS
SELECT c.id, c.name, t.name AS topic, c.kind, c.host, c.port, c.username, c.note, c.has_secret,
    c.created_at, c.updated_at, c.bound, c.host_keys
FROM credentials AS c
JOIN topics AS t ON t.id = c.topic_id;

CREATE TABLE secret_uses_next (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    action TEXT NOT NULL CHECK (
        action IN (
            'reveal', 'exec', 'migrate-export', 'disable-confirm', 'ssh', 'unbind', 'handover',
            'http', 'repin', 'enable-exec', 'widen-window', 'reseal'
        )
    ),
    credential TEXT,
    command TEXT,
    outcome TEXT NOT NULL CHECK (
        outcome IN ('given', 'approved', 'denied', 'no-prompt', 'remembered')
    ),
    seal TEXT
) STRICT;

INSERT INTO secret_uses_next (id, at, action, credential, command, outcome)
SELECT id, at, action, credential, command, outcome FROM secret_uses;

DROP TABLE secret_uses;

ALTER TABLE secret_uses_next RENAME TO secret_uses;

CREATE TABLE approval_grants (
    credential TEXT NOT NULL,
    action TEXT NOT NULL CHECK (action IN ('exec', 'ssh', 'http')),
    until INTEGER NOT NULL,
    PRIMARY KEY (credential, action)
) STRICT;

CREATE TABLE integrity (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    seal TEXT NOT NULL
) STRICT;
