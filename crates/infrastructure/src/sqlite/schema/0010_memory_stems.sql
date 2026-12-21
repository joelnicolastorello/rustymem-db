-- Stems of each memory's words (decision 0030), so `find` also matches other forms of a word.
-- `rustymem_stems` is registered by every connection this build opens.
CREATE VIRTUAL TABLE memory_stems USING fts5 (
    name, description, body,
    tokenize = 'unicode61 remove_diacritics 2'
);

INSERT INTO memory_stems (rowid, name, description, body)
SELECT id, rustymem_stems(name), rustymem_stems(description), rustymem_stems(body)
FROM memories;

CREATE TRIGGER memory_stems_after_insert AFTER INSERT ON memories BEGIN
    INSERT INTO memory_stems (rowid, name, description, body)
    VALUES (new.id, rustymem_stems(new.name), rustymem_stems(new.description),
        rustymem_stems(new.body));
END;

CREATE TRIGGER memory_stems_after_delete AFTER DELETE ON memories BEGIN
    DELETE FROM memory_stems WHERE rowid = old.id;
END;

CREATE TRIGGER memory_stems_after_update AFTER UPDATE OF id, name, description, body ON memories
BEGIN
    DELETE FROM memory_stems WHERE rowid = old.id;
    INSERT INTO memory_stems (rowid, name, description, body)
    VALUES (new.id, rustymem_stems(new.name), rustymem_stems(new.description),
        rustymem_stems(new.body));
END;
