-- Topics group memories and credentials; the session index lists them.
CREATE TABLE topics (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    description TEXT CHECK (description IS NULL OR length(description) BETWEEN 1 AND 300),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

-- One fact, rule or reference per row.
CREATE TABLE memories (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    topic_id INTEGER NOT NULL REFERENCES topics (id) ON DELETE RESTRICT,
    kind TEXT NOT NULL CHECK (kind IN ('user', 'feedback', 'project', 'reference')),
    description TEXT NOT NULL CHECK (length(description) BETWEEN 1 AND 300),
    body TEXT NOT NULL,
    pinned INTEGER NOT NULL DEFAULT 0 CHECK (pinned IN (0, 1)),
    archived INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX memories_by_topic ON memories (topic_id, archived);

-- Credential metadata; secrets live in the system keychain.
CREATE TABLE credentials (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL UNIQUE,
    topic_id INTEGER NOT NULL REFERENCES topics (id) ON DELETE RESTRICT,
    kind TEXT NOT NULL CHECK (kind IN ('ssh', 'http', 'database', 'api', 'other')),
    host TEXT,
    port INTEGER CHECK (port IS NULL OR port BETWEEN 1 AND 65535),
    username TEXT,
    note TEXT,
    has_secret INTEGER NOT NULL DEFAULT 0 CHECK (has_secret IN (0, 1)),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
) STRICT;

CREATE INDEX credentials_by_topic ON credentials (topic_id);

CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL
) STRICT;

-- Autosave bookkeeping per assistant session.
CREATE TABLE hook_sessions (
    session_id TEXT PRIMARY KEY,
    transcript_offset INTEGER NOT NULL CHECK (transcript_offset >= 0),
    calls_since_save INTEGER NOT NULL CHECK (calls_since_save >= 0),
    reminders INTEGER NOT NULL CHECK (reminders >= 0),
    updated_at INTEGER NOT NULL
) STRICT;

CREATE VIEW memory_rows AS
SELECT m.id, m.name, t.name AS topic, m.kind, m.description, m.body, m.pinned, m.archived,
    m.created_at, m.updated_at
FROM memories AS m
JOIN topics AS t ON t.id = m.topic_id;

CREATE VIEW credential_rows AS
SELECT c.id, c.name, t.name AS topic, c.kind, c.host, c.port, c.username, c.note, c.has_secret,
    c.created_at, c.updated_at
FROM credentials AS c
JOIN topics AS t ON t.id = c.topic_id;

-- Full-text indexes kept in step by triggers; accents are ignored.
CREATE VIRTUAL TABLE memory_search USING fts5 (
    name, description, body,
    content = 'memories', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER memories_after_insert AFTER INSERT ON memories BEGIN
    INSERT INTO memory_search (rowid, name, description, body)
    VALUES (new.id, new.name, new.description, new.body);
END;

CREATE TRIGGER memories_after_delete AFTER DELETE ON memories BEGIN
    INSERT INTO memory_search (memory_search, rowid, name, description, body)
    VALUES ('delete', old.id, old.name, old.description, old.body);
END;

CREATE TRIGGER memories_after_update AFTER UPDATE ON memories BEGIN
    INSERT INTO memory_search (memory_search, rowid, name, description, body)
    VALUES ('delete', old.id, old.name, old.description, old.body);
    INSERT INTO memory_search (rowid, name, description, body)
    VALUES (new.id, new.name, new.description, new.body);
END;

CREATE VIRTUAL TABLE credential_search USING fts5 (
    name, host, username, note,
    content = 'credentials', content_rowid = 'id',
    tokenize = 'unicode61 remove_diacritics 2'
);

CREATE TRIGGER credentials_after_insert AFTER INSERT ON credentials BEGIN
    INSERT INTO credential_search (rowid, name, host, username, note)
    VALUES (new.id, new.name, new.host, new.username, new.note);
END;

CREATE TRIGGER credentials_after_delete AFTER DELETE ON credentials BEGIN
    INSERT INTO credential_search (credential_search, rowid, name, host, username, note)
    VALUES ('delete', old.id, old.name, old.host, old.username, old.note);
END;

CREATE TRIGGER credentials_after_update AFTER UPDATE ON credentials BEGIN
    INSERT INTO credential_search (credential_search, rowid, name, host, username, note)
    VALUES ('delete', old.id, old.name, old.host, old.username, old.note);
    INSERT INTO credential_search (rowid, name, host, username, note)
    VALUES (new.id, new.name, new.host, new.username, new.note);
END;
