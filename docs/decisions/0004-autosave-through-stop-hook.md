# 0004 Autosave through the Stop hook

Claude decides what is worth saving; the tool only reminds it. The Stop hook counts tool calls in
the transcript since the last memory write and blocks once with a short reason when the threshold
is reached. No extra model runs, no observer agent, no tokens spent when nothing happens. A
background summarizer was rejected because it costs tokens on every turn and saves noise.

Amended 2026-12-16: only commands that store knowledge count as a save (`add`, `append`, `edit`,
`cred add`, `import` without `--dry-run`); reads such as `cred show --reveal`, which run at every
connection, used to reset the count. Only the calls after the last save of a stretch count, so an
early save no longer hides later work. The rule lives in the domain (`Activity`).
