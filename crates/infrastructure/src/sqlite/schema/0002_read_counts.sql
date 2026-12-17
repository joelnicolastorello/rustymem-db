-- How often and when `show` last printed each memory; never-read memories have no moment.
ALTER TABLE memories ADD COLUMN read_count INTEGER NOT NULL DEFAULT 0 CHECK (read_count >= 0);
ALTER TABLE memories ADD COLUMN last_read_at INTEGER;

-- A read must not rebuild the full-text entry: only the indexed columns do.
DROP TRIGGER memories_after_update;

CREATE TRIGGER memories_after_update AFTER UPDATE OF name, description, body ON memories BEGIN
    INSERT INTO memory_search (memory_search, rowid, name, description, body)
    VALUES ('delete', old.id, old.name, old.description, old.body);
    INSERT INTO memory_search (rowid, name, description, body)
    VALUES (new.id, new.name, new.description, new.body);
END;
