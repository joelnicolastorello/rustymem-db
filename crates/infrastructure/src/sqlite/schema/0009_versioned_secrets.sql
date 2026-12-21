-- From schema 9 (decision 0029): each database keeps its secrets in a keychain namespace of its
-- own, one entry per version of each secret, and records here which version is current. This
-- migration never touches the keychain: secrets stored by older versions stay in the shared
-- service, read from there, until `cred handover --in-place` moves them.

-- The namespace of this database, random and never copied by a restore, and the path where it
-- was claimed: a copy of the file opened elsewhere reads secrets but never writes or deletes one.
CREATE TABLE installation (
    singleton INTEGER PRIMARY KEY CHECK (singleton = 1),
    namespace TEXT NOT NULL CHECK (
        length(namespace) = 32 AND namespace NOT GLOB '*[^0-9a-f]*'
    ),
    claimed_path TEXT,
    next_version INTEGER NOT NULL DEFAULT 1 CHECK (next_version >= 1)
) STRICT;

INSERT INTO installation (singleton, namespace) VALUES (1, lower(hex(randomblob(16))));

-- The current version of each credential's secret; no row means the shared service of 0.8.
-- A credential cannot be deleted while a version is recorded: its secret is retired first.
CREATE TABLE secret_versions (
    credential TEXT PRIMARY KEY REFERENCES credentials (name),
    version INTEGER NOT NULL UNIQUE CHECK (version >= 1),
    holder TEXT CHECK (
        holder IS NULL OR (length(holder) = 64 AND holder NOT GLOB '*[^0-9a-f]*')
    )
) STRICT;

-- Entries whose fate is not settled: `pending` versions written (or reserved for another
-- build) and not adopted yet, and `retired` entries to delete; a retired row without a version
-- is the credential's entry in the shared service.
CREATE TABLE secret_journal (
    id INTEGER PRIMARY KEY,
    credential TEXT NOT NULL,
    version INTEGER CHECK (version IS NULL OR version >= 1),
    state TEXT NOT NULL CHECK (state IN ('pending', 'retired')),
    since INTEGER NOT NULL,
    CHECK (state = 'retired' OR version IS NOT NULL)
) STRICT;

CREATE UNIQUE INDEX secret_journal_one_row_per_version
ON secret_journal (version) WHERE version IS NOT NULL;

-- A setting name with spaces around it reads as no setting (decision 0029, finding 1); new rows
-- must use the exact name.
CREATE TRIGGER settings_keys_are_exact
BEFORE INSERT ON settings
WHEN NEW.key <> trim(NEW.key)
BEGIN
    SELECT RAISE(ABORT, 'a setting name has spaces around it');
END;
