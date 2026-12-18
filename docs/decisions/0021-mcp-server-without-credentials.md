# 0021 An MCP server for other clients, with memories only

Claude Code reads memory through the command line and two hooks, which load only the compact
index. Clients without a shell or without hooks (Cursor, Claude Desktop, other agents) speak MCP.
`rustymem mcp` serves them over standard input and output (newline-delimited JSON-RPC, protocol
2025-06-18), synchronously, from the same binary and database.

- Four tools with one-line descriptions, `find`, `show`, `add` and `append`, and the index as the
  resource `rustymem://index`. A client puts the tool list in context every session, so it is kept
  small: the `tools/list` reply is about 890 bytes (~220 tokens), measured by
  `scripts/benchmark-tokens.sh`.
- No credentials, by construction: the MCP module receives only the memory, topic, search,
  settings, work and clock ports, never the credential repository, the keychain, the program
  runner or the gate, and `find` drops credential hits. A connected client can neither see nor
  use a secret through MCP.
- The setting `mcp` (on by default) lets the owner refuse to serve (`rustymem config set mcp off`);
  nothing starts the server unless a client is configured to run it.
- The Claude Code plugin does not register it: the command line and the hooks cost less there.
