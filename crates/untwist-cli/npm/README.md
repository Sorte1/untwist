# untwist-mcp

Runs [untwist](https://github.com/Sorte1/untwist) as an MCP server, so an AI agent can
deobfuscate, unpack and read JavaScript through tool calls.

```sh
npx -y untwist-mcp@latest
```

The package downloads the untwist release binary for this platform that matches its own version,
checks the archive and the extracted binary against the SHA-256 sums recorded in the package when
it was published, caches it, and runs `untwist mcp` with the arguments given. The cached binary is
checked again on every start and downloaded afresh when it does not match. `@latest` picks up a new
release each time the host starts the server; the binary's own auto-update is turned off under the
launcher (`UNTWIST_MCP_AUTO_UPDATE=1` keeps it on, but the next start puts the recorded binary
back). A copy without `checksums.json` (a checkout) refuses to download unless
`UNTWIST_MCP_ALLOW_UNPINNED=1` is set. Downloads stop after 300 seconds.

Builds exist for x86_64 and aarch64 Linux (glibc 2.34 or newer), x86_64 and aarch64 macOS and
x86_64 Windows.
Elsewhere, install untwist with `cargo install untwist-cli` and run `untwist mcp`.

`UNTWIST_MCP_BINARY` runs a given untwist binary instead of downloading one, and
`UNTWIST_MCP_CACHE` moves the download cache.

Setup for Claude Code, Claude Desktop and Cursor, the tool list and the network uses are in
[docs/mcp.md](https://github.com/Sorte1/untwist/blob/main/docs/mcp.md).
