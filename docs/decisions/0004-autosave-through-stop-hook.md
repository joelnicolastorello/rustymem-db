# 0004 Autosave through the Stop hook

Claude decides what is worth saving; the tool only reminds it. The Stop hook counts tool calls in
the transcript since the last memory write and blocks once with a short reason when the threshold
is reached. No extra model runs, no observer agent, no tokens spent when nothing happens. A
background summarizer was rejected because it costs tokens on every turn and saves noise.
