# untwist-mcp

Runs [untwist](https://github.com/Sorte1/untwist) as an MCP server, so an AI agent can
deobfuscate, unpack and read JavaScript through tool calls.

```sh
npx -y untwist-mcp@latest
```

The package downloads the untwist release binary for this platform that matches its own version,
checks it against the SHA-256 recorded in the package when it was published, caches it, and runs
`untwist mcp` with the arguments given. `@latest` picks up a new release each time the host starts
the server; the binary's own auto-update is turned off under the launcher (set
`UNTWIST_MCP_AUTO_UPDATE=1` to keep it on).

Builds exist for x86_64 and aarch64 Linux (glibc), x86_64 and aarch64 macOS and x86_64 Windows.
Elsewhere, install untwist with `cargo install untwist-cli` and run `untwist mcp`.

`UNTWIST_MCP_BINARY` runs a given untwist binary instead of downloading one, and
`UNTWIST_MCP_CACHE` moves the download cache.

Setup for Claude Code, Claude Desktop and Cursor, the tool list and the network uses are in
[docs/mcp.md](https://github.com/Sorte1/untwist/blob/main/docs/mcp.md).
