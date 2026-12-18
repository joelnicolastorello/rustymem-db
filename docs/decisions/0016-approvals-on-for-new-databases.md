# 0016 Approvals on for new databases; older ones keep their value

Until 0.4.0 `reveal-confirm` defaulted to `off`: an assistant tricked by a prompt injection could
read any stored secret without anyone being asked, unless the user had found the setting. A
security control that is off by default protects almost nobody.

From 0.5.0 (schema 4) `RevealConfirm::default()` is `On`, so a new database asks before every
secret is handed out (decision 0015).

Turning it on for existing installations was rejected: an update would start showing dialogs
that nobody asked for, and some users run rustymem precisely so that an assistant can use their
lab credentials without being asked. So migration 0004 runs only on a database made by an older version: if it never stored a value, it
gets an explicit `off`, which keeps the behaviour it had. The migration runner skips it for a new
database (version 0), which still takes version 4. A database that already chose `on` or `off`
keeps its choice. A backup or a migration bundle from before 0.5.0 is migrated the same way when
it is restored.

To change it afterwards: `rustymem config set reveal-confirm on` needs nothing;
`rustymem config set reveal-confirm off` needs one approval, as before.

Tests: every command-line test runs with `RUSTYMEM_APPROVAL=none`, so with approvals on by
default no test can open a real dialog; the use-case tests state the setting they need.
