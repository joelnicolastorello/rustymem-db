---
name: save
description: Save durable facts from this conversation to rustymem-db long-term memory, or look memory up. Use when the user asks to remember, save or note something, when the rustymem autosave reminder appears, after substantial work, and before asking the user something that memory may already hold.
---

# rustymem-db: recall and save

The session index (pinned rules and topics) is already in context. Fetch details only when needed:

- `rustymem find <words>`: best five hits as one-line summaries; `-t <topic>`, `-n <count>`.
- `rustymem show <name>...`: whole memories, several in one call.
- `rustymem topics show <topic>`: everything in a topic.
- `rustymem cred show <name>`: credential metadata. `--reveal` prints only the secret; pass it inline
  through an environment variable or standard input, never as a command argument (other processes
  can read arguments), and never repeat it in the chat:
  `SSHPASS="$(rustymem cred show <name> --reveal)" sshpass -e ssh user@host`,
  `PGPASSWORD="$(rustymem cred show <name> --reveal)" psql -h host -U user db`.

## What to save

- Facts that will matter in a future session: decisions and their reason, user preferences and
  corrections, project state and next steps, where things live (hosts, paths, URLs), how to do a
  recurring task.
- Not: what code, git history or project docs already record; progress that only matters to this
  session; anything not verified.

## How to save with few tokens

1. Search first with `rustymem find <key words>`. If a memory covers the fact, extend it with
   `rustymem append <name> "<new fact>"`, or change one field with `rustymem edit <name> -d "<line>"`.
2. Otherwise add one fact per memory:
   `rustymem add <name> -t <topic> -k <user|feedback|project|reference> -d "<one line>" -b "<body>"`
   - For a long body use `-b -` and a quoted heredoc on standard input.
   - Name: lowercase kebab-case. Topic: reuse one from the index when it fits.
   - Description: one specific line of at most 150 characters; it is what search results show.
   - Body: short, with absolute dates. Feedback and project memories add `Why:` and `How to apply:` lines.
   - `--pin` only for rules every session must know; keep pinned memories few.
3. Credentials: `printf '%s' "$SECRET" | rustymem cred add <name> -t <topic> -k ssh --host <host> --port <port> -u <user> --note "<what>" --secret-stdin`.
   The secret goes to the system keychain, never into a memory body. Reading a credential is not a
   save; only `add`, `append`, `edit`, `cred add` and `import` count for the autosave reminder.
4. A wrong or outdated memory is fixed with `edit`, or archived with `rustymem rm <name>`
   (`rustymem restore <name>` brings it back).
5. Answer with one line naming what you saved, or nothing when nothing qualified.
