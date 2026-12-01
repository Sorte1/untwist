# MCP server

`untwist mcp` serves Untwist's tools to an AI agent over the
[Model Context Protocol](https://modelcontextprotocol.io) on stdio, so the agent can deobfuscate,
unpack and read the scripts of a web UI it is reversing through tool calls. It uses the official
Rust SDK (`rmcp`). Untwist never runs the JavaScript it is given; the server only reads and writes
files and starts the `untwist` binary on them.

## Setup

Install the CLI (`cargo install untwist-cli`, or a release binary from GitHub), or let npm fetch
the release binary for you with `npx -y untwist-mcp@latest` (see
[the launcher](#the-npx-launcher)).

### Claude Code

```sh
claude mcp add untwist -- untwist mcp
```

or, without installing the CLI:

```sh
claude mcp add untwist -- npx -y untwist-mcp@latest
```

The server's workspace is the directory Claude Code starts it in. Pass `--workspace DIR` after
`mcp` to pin it.

### Claude Desktop, Cursor and other hosts

Add the server to the host's MCP configuration (`claude_desktop_config.json` for Claude Desktop,
`.cursor/mcp.json` or `~/.cursor/mcp.json` for Cursor):

```json
{
  "mcpServers": {
    "untwist": {
      "command": "untwist",
      "args": ["mcp", "--workspace", "/path/to/project"]
    }
  }
}
```

With the npm launcher:

```json
{
  "mcpServers": {
    "untwist": {
      "command": "npx",
      "args": ["-y", "untwist-mcp@latest", "--workspace", "/path/to/project"]
    }
  }
}
```

Desktop hosts often start servers in a directory you do not expect, so give `--workspace`.

### Options

| Option | Meaning |
| --- | --- |
| `--workspace DIR` | The only directory the tools read and write (default: the current directory). The home directory and a filesystem root are refused as workspaces. A path outside it, a `..` that climbs out of it, a symbolic link that leads out of it or into a hidden name, and a hidden name (`.env`, `.ssh/`, `.git/`) outside the work directory are refused; directory listings leave hidden names out. A hard link cannot be told apart from the file it links to, so a hard link to a hidden file under another name is readable: keep secrets out of the workspace. |
| `--work-dir DIR` | Where results are written, inside the workspace (default: `.untwist-mcp`). It and every directory between it and the workspace must be real directories (a symbolic link is refused, so a checked-out `.untwist-mcp -> .git` link cannot redirect the results), and it may not sit under a hidden directory. |
| `--no-auto-update` | Do not check for new releases (see [Auto-update](#auto-update)). |

## Tools

Every tool writes its results under the work directory and answers with paths and a short summary;
big outputs are never returned inline. Page through them with `read_output`.

| Tool | What it does |
| --- | --- |
| `deobfuscate` | Deobfuscate and unminify `code` (inline text) or `path` (a file in the workspace). Options: `lane` (`default` or `unsafe`), `rename` (`none`, `mangle`, `simple`, `smart`, `unique`), `restore` (`["svelte", "solid"]`), `libraries` (`builtin`, `cache`, `none`), `unpack`, `single_file`, `timeout_secs`. Returns the output path, input and output sizes, the rewrites per stage and the busiest passes, the bundle and libraries found, the report's notes with their codes, and the path of the full JSON report. |
| `unpack` | Split a bundle into a module tree (deobfuscation off unless `deobfuscate: true`). Returns the bundler, every module path with its size and id, the entry, and the libraries recognised. `lane: "unsafe"` unpacks a bundle the default lane refuses (for example `SLOPPY_FRAME`). |
| `read_output` | Read a file or list a directory inside the workspace: `start_line` / `max_lines` (at most 1000) for a page, `start_column` for minified files with long lines, or `search` (plain text, `ignore_case`, `max_matches`) for `line:column` hits with a snippet. |
| `restore` | Write compiled Svelte 5 or SolidJS components (`frameworks`, default both) back as `.svelte` / `.jsx` files and list them. |
| `explain` | Explain note and refusal codes (`STRING_ARRAY_FOUND`) or note lines copied from a report; with no `queries`, list the codes (`filter` narrows the list). [docs/guarantees.md](guarantees.md#notes-and-refusals) describes every code. |
| `fetch` | Download a page and the scripts it loads (`<script src>`, `modulepreload`, `<link rel=preload as=script>`, and inline scripts unless `include_inline: false`) into the work directory, or a single script when the URL is one. See [Network use](#network-use). |
| `libraries` | `status` shows the cached library collection; `update` downloads the latest one, as `untwist libraries update` does. |

At most two engine runs (`deobfuscate`, `unpack`, `restore`, `fetch`, `libraries`) go at once; more calls wait.

Inputs given by path are copied into the run directory before the engine reads them, at most
256 MiB each; inline code is limited to 16 MiB. Each run has a time limit (`timeout_secs`, default
300 seconds, at most an hour), after which the engine is stopped.

Every file the tools write or read holds text from the program under analysis. The server's
instructions say so, every piece of such text in a result (file lines, notes, module paths, engine
messages, fetched URLs, the reason a fetch failed) sits between `begin/end untrusted content
<nonce>` markers with a fresh random nonce, and control characters and invisible format characters
(Unicode tag characters, variation selectors, soft hyphens, Hangul fillers) are escaped as
`\u{...}`, so a person reading the transcript sees what the agent saw. A workspace file name
shown outside the markers (the `input:` line, the head of a `read_output` answer) has every
character other than letters, digits and `-_./@+` replaced by `_`. The text can still try to
steer an agent; treat it as data. Keep secrets out of the workspace: an agent that is talked into it can read any
file there that is not hidden and pass it to `fetch`.

## Auto-update

By default the server checks GitHub Releases for `Sorte1/untwist` when it starts and every 24
hours. When the latest release is newer than the running version, it first checks that it can
write next to its binary, then downloads the release's `.sha256` file and its `.sha256.sig`
signature and checks the signature against the Ed25519 release key compiled into the running
binary (see [Release signing](#release-signing)); only then does it download the archive, check it
against the signed SHA-256, extract the `untwist` binary, check that it reports the expected
version, and move it over the running binary in one rename (on Windows the old binary is renamed
to `untwist.exe.old` first). The next tool result says so: tool runs use the new binary from then
on, and restarting the MCP server (or the host) moves the server itself to the new version. An
engine run that started before the swap and has to start another worker finds a different
version at the path and finishes in its own process instead. A pre-release, a draft or an older
version is never installed. The check is skipped for a binary inside a cargo `target` directory.
A release that fails a check (a bad signature or checksum, a binary that does not start, a
directory the server cannot write) is not downloaded again until the server restarts. Files the
updater itself left behind and that are older than a day are removed on start: staged files named
exactly `.untwist.update-<pid>-<time>` and, on Windows only, `untwist.exe.old` and
`untwist.exe.old-<pid>`. No other file next to the binary is touched.

An update replaces the binary with the release build for this platform, also when the running
binary was built by `cargo install` with other features; install with `--no-auto-update` (or turn
it off below) to keep a custom build.

Turn it off with any of:

- `untwist mcp --no-auto-update`
- `UNTWIST_MCP_AUTO_UPDATE=0` in the server's environment
- `{"auto_update": false}` in `$XDG_CONFIG_HOME/untwist/mcp.json` (`~/.config/untwist/mcp.json`;
  `%APPDATA%\untwist\mcp.json` on Windows)

The same update runs by hand with `untwist update`; `untwist update --check` only says whether a
newer release exists. `untwist update` and `untwist mcp` are commands, so a file named `update`
or `mcp` is read with `untwist ./update`; the CLI prints a note when such a file exists.

### Release signing

The release workflow signs each archive's `.sha256` file with an Ed25519 key whose private half is
a repository secret (`UNTWIST_RELEASE_SIGNING_KEY`) and is not stored in GitHub releases; its
public half is `crates/untwist-cli/release-key.pub` and is compiled into the binary. A release
uploaded with a stolen GitHub token or by a compromised workflow without that secret cannot pass
the check, and the signed file names the archive, so an older signed release cannot stand in for
a newer one. The signature does not help against someone who holds the secret. A binary built
without a key (the key file is empty, as in a checkout before the key was set up) never installs
updates and says so on stderr. `RELEASING.md` describes creating, storing and rotating the key.

To check an archive by hand:

```sh
printf '302a300506032b6570032100%s' "$(cat crates/untwist-cli/release-key.pub)" | xxd -r -p > release-key.der
openssl pkeyutl -verify -pubin -keyform DER -inkey release-key.der -rawin \
  -in untwist-vX.Y.Z-<target>.tar.gz.sha256 -sigfile untwist-vX.Y.Z-<target>.tar.gz.sha256.sig
sha256sum -c untwist-vX.Y.Z-<target>.tar.gz.sha256
```

## The npx launcher

The `untwist-mcp` npm package has no code of its own beyond a launcher. Run with
`npx -y untwist-mcp@latest`, it downloads the release archive of its own version for this
platform, checks it against the SHA-256 recorded in the package when it was published (the
package is published with npm provenance), checks the extracted binary against its own recorded
SHA-256, caches the binary (`$XDG_CACHE_HOME/untwist-mcp`, `~/Library/Caches/untwist-mcp` on
macOS, `%LOCALAPPDATA%\untwist-mcp` on Windows, or `UNTWIST_MCP_CACHE`) and runs `untwist mcp`
with the arguments given. The cached binary is hashed again on every start and downloaded again
when it does not match. Downloads time out after 300 seconds. Since `@latest` resolves to the
newest package and every release publishes one, it starts the newest release each time the host
starts the server. The launcher turns the binary's own auto-update off (unless
`UNTWIST_MCP_AUTO_UPDATE` is set; a binary that updated itself is then replaced by the recorded
one on the next start), so the cached binary stays the one whose checksum the package recorded.
A launcher without `checksums.json` (run from a checkout) refuses to start unless
`UNTWIST_MCP_ALLOW_UNPINNED=1` is set, which falls back to the release's `.sha256` file.
`UNTWIST_MCP_BINARY=/path/to/untwist` runs a binary you already have.

Builds exist for x86_64 and aarch64 Linux (glibc 2.34 or newer), x86_64 and aarch64 macOS and
x86_64 Windows.

## Network use

The server uses the network only for:

1. **The update check**, unless turned off: `api.github.com` for the latest release and, when it is
   newer, `github.com` release downloads (the checksum and signature first, the archive only when
   they check out).
2. **The `fetch` tool**, only for the URL passed in that call and the scripts its page names. It
   sends no cookies and no credentials (a URL with a user name or password is refused), refuses
   addresses on loopback, private, link-local, shared and other reserved ranges (also after a
   redirect, checked on every resolved address), follows at most 5 redirects, and stops at 32 MiB
   per file, 128 MiB and 64 scripts per call, and 180 seconds; the search for script tags in the
   page is linear in its size and stops at the same deadline.
3. **`libraries update`**, which downloads the library collection from `untwist.dev`.

The npx launcher downloads the release archive from GitHub on its first run for a version.
