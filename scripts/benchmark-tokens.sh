#!/bin/sh
# Measures what each session start loads for 50, 200 and 500 synthetic memories:
# Claude Code auto memory (MEMORY.md, one line per memory, first 200 lines or 25 KB),
# everything kept in one CLAUDE.md, and the rustymem index; then what the MCP mode adds.
# Usage: sh scripts/benchmark-tokens.sh [path/to/rustymem]
# Tokens are estimated as bytes / 4; the corpus is deterministic, so runs are comparable.
set -eu

RUSTYMEM=${1:-rustymem}
# Only the throwaway databases below: an inherited agent socket, database or test keychain
# would send the writes elsewhere.
unset RUSTYMEM_AGENT RUSTYMEM_CALLER RUSTYMEM_DB RUSTYMEM_TEST_VAULT
TOPICS=16
PINNED=8
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT

# Characters of standard input.
chars() { wc -c | tr -d ' '; }

# Estimated tokens for a number of characters.
tokens() { echo $(( ($1 + 3) / 4 )); }

# One synthetic memory: name, topic, description and a body of about 800 characters.
memory_fields() {
    i=$1
    topic="topic-$(( i % TOPICS ))"
    name="fact-$i"
    description="How service $i in $topic is set up, which host runs it and what to check first"
    body="Service $i runs on host-$i.lab.example as user deploy. It was set up on day $i with the \
standard layout: configuration in /etc/service-$i, logs in /var/log/service-$i, data on the second \
disk. Restart it with systemctl restart service-$i and check the health page on port 80$((i % 10))0. \
Known issue: after an update the cache folder must be emptied, otherwise the first request times \
out. The owner prefers changes on weekdays before noon and wants a short note after each change. \
Backups run nightly at 02:$((i % 60)) and keep fourteen copies; restoring one takes about ten \
minutes. Related: firewall rule $i, monitoring check $i and the runbook page for $topic."
}

# Builds the three stores for one size and prints a table row.
measure() {
    count=$1
    dir="$WORK/$count"
    mkdir -p "$dir/memory"
    db="$dir/memory.db"
    : > "$dir/memory/MEMORY.md"
    : > "$dir/CLAUDE.md"
    i=1
    while [ "$i" -le "$count" ]; do
        memory_fields "$i"
        pin=""
        [ "$i" -le "$PINNED" ] && pin="--pin"
        # shellcheck disable=SC2086
        RUSTYMEM_DB="$db" "$RUSTYMEM" add "$name" -t "$topic" -k reference -d "$description" -b "$body" $pin > /dev/null
        printf -- '- [Service %s](%s.md) — %s\n' "$i" "$name" "$description" >> "$dir/memory/MEMORY.md"
        printf '## %s\n%s\n\n%s\n\n' "$name" "$description" "$body" >> "$dir/CLAUDE.md"
        i=$((i + 1))
    done
    t=0
    while [ "$t" -lt "$TOPICS" ]; do
        RUSTYMEM_DB="$db" "$RUSTYMEM" topics set "topic-$t" "Services and hosts of area $t" > /dev/null
        t=$((t + 1))
    done
    # Auto memory loads the first 200 lines or 25 KB of MEMORY.md, whichever comes first.
    loaded=$(head -n 200 "$dir/memory/MEMORY.md" | head -c 25600 | chars)
    shown=$(head -n 200 "$dir/memory/MEMORY.md" | head -c 25600 | grep -c '^- \[' || true)
    hidden=$((count - shown))
    whole=$(chars < "$dir/CLAUDE.md")
    index=$(RUSTYMEM_DB="$db" "$RUSTYMEM" index | chars)
    printf '| %s | %s (~%s) | %s | %s (~%s) | %s (~%s) |\n' \
        "$count" "$loaded" "$(tokens "$loaded")" "$hidden" \
        "$index" "$(tokens "$index")" "$whole" "$(tokens "$whole")"
}

echo "| Memories | Auto memory: MEMORY.md loaded, bytes (~tokens) | Memories missing from that index | rustymem index, bytes (~tokens) | All in one CLAUDE.md, bytes (~tokens) |"
echo "| ---: | ---: | ---: | ---: | ---: |"
for size in 50 200 500; do
    measure "$size"
done

# MCP mode: the client puts the tool list in context every session, whatever the size of the store.
db="$WORK/mcp.db"
reply=$(printf '%s\n%s\n' \
    '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"benchmark","version":"1"}}}' \
    '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' |
    RUSTYMEM_DB="$db" "$RUSTYMEM" mcp | sed -n 2p)
listed=$(printf '%s' "$reply" | chars)
echo
echo "MCP mode (rustymem mcp): the tools/list reply is $listed bytes (~$(tokens "$listed") tokens) per session; the index resource, when a client reads it, is the rustymem index above."
