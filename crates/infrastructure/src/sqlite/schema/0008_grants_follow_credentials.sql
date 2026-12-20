-- From schema 8 (decision 0026): a remembered approval belongs to the credential as it was when
-- the owner approved. Deleting, rotating, rebinding or otherwise changing the credential drops
-- its approvals, and so does any change of `approval-window`, so a shorter window never keeps a
-- longer approval and a credential recreated under the same name never inherits one. The log
-- also names `manage`: the owner approving an assistant's change of a credential that has a
-- secret (its destination, its binding or the secret itself). SQLite cannot change a CHECK, so
-- the log table is rebuilt with its rows and seals.
CREATE TRIGGER grants_go_with_deleted_credentials
AFTER DELETE ON credentials
BEGIN
    DELETE FROM approval_grants WHERE credential = OLD.name;
END;

CREATE TRIGGER grants_go_with_changed_credentials
AFTER UPDATE ON credentials
BEGIN
    DELETE FROM approval_grants WHERE credential IN (OLD.name, NEW.name);
END;

CREATE TRIGGER grants_go_with_a_new_window
AFTER INSERT ON settings
WHEN NEW.key = 'approval-window'
BEGIN
    DELETE FROM approval_grants;
END;

CREATE TRIGGER grants_go_with_a_changed_window
AFTER UPDATE ON settings
WHEN NEW.key = 'approval-window' AND NEW.value IS NOT OLD.value
BEGIN
    DELETE FROM approval_grants;
END;

-- Approvals remembered before schema 8 were never tied to a version of their credential, so
-- none is carried over. The installers release the seal before the new build opens the
-- database and seal again after, so this does not count as tampering.
DELETE FROM approval_grants;

CREATE TABLE secret_uses_next (
    id INTEGER PRIMARY KEY,
    at INTEGER NOT NULL,
    action TEXT NOT NULL CHECK (
        action IN (
            'reveal', 'exec', 'migrate-export', 'disable-confirm', 'ssh', 'unbind', 'handover',
            'http', 'repin', 'enable-exec', 'widen-window', 'reseal', 'manage'
        )
    ),
    credential TEXT,
    command TEXT,
    outcome TEXT NOT NULL CHECK (
        outcome IN ('given', 'approved', 'denied', 'no-prompt', 'remembered')
    ),
    seal TEXT
) STRICT;

INSERT INTO secret_uses_next (id, at, action, credential, command, outcome, seal)
SELECT id, at, action, credential, command, outcome, seal FROM secret_uses;

DROP TABLE secret_uses;

ALTER TABLE secret_uses_next RENAME TO secret_uses;
