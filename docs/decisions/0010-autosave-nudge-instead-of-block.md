# 0010 Autosave nudge instead of block

The Stop hook used to block the stop after 25 tool calls without a save. It fired at bad moments
(while waiting for background work, in the middle of a task), cost a whole extra model turn and
added a message after the final answer.

Now only work counts: edit tools and shell commands that are not read-only (a small heuristic in
the domain). The Stop hook only counts and prints nothing. The nudge is plain context printed by
the `UserPromptSubmit` hook once 15 work calls pass without a save, and by `SessionStart` right
after a compaction that followed any work without a save. At most 3 nudges per session.

Trade-off: a session that ends without another prompt gets no nudge.
