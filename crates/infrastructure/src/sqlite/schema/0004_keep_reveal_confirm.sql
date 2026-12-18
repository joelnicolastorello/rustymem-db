-- From schema 4 a new database asks before each secret is handed out (reveal-confirm defaults to
-- on). A database made by an older version keeps the behaviour it had: if it never chose a value,
-- it gets an explicit "off". A new database skips this migration (decision 0016).
INSERT INTO settings (key, value)
SELECT 'reveal-confirm', 'off'
WHERE NOT EXISTS (SELECT 1 FROM settings WHERE key = 'reveal-confirm');
