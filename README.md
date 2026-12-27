<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/logo-dark.svg">
    <img src="docs/assets/logo.svg" alt="Untwist" width="270">
  </picture>
</p>

Untwist turns obfuscated, minified or bundled JavaScript back into readable source. It never runs
the code you give it.

**Try it in your browser: [untwist.dev](https://untwist.dev)**. Your code never leaves the page.

```js
// before
function _0x1a(i){return _0x2b()[i]}function _0x2b(){const w=['log','Hello, ','toUpperCase'];_0x2b=function(){return w};return _0x2b()}function greet(n){if(!n)return!1;console[_0x1a(0)](_0x1a(1)+n[_0x1a(2)]());return!0}greet('world');

// after
function greet(n) {
  if (!n) {
    return false;
  }
  console.log("Hello, " + n.toUpperCase());
  return true;
}
greet("world");
```

## Features

- **Deobfuscate:** decodes hidden strings, untangles control flow and removes anti-debugging code.
- **Unminify:** restores readable statements and modern syntax.
- **Unpack:** splits webpack, browserify, esbuild, Parcel and other bundles into modules.
- **Rename:** gives variables readable names, if you ask for it.

[All features](docs/features.md)

## Install

```sh
cargo install untwist-cli
```

This needs Rust 1.98 or newer. You can also download a binary from the
[latest release](https://github.com/Sorte1/untwist/releases/latest).

## Usage

```sh
untwist input.js                  # print the result
untwist input.js -o out           # write it to a folder, with one file per module for bundles
untwist input.js --rename smart   # also give variables readable names
untwist input.js --unsafe         # decode more
```

By default, Untwist only changes what it can prove safe, so the output behaves like the input.
`--unsafe` decodes more, but assumes the code doesn't tamper with JavaScript's built-ins.
[More about the two modes](docs/lanes.md)

[All options](docs/usage.md)

## Use it from code

| | Install | Docs |
| --- | --- | --- |
| JavaScript | `npm install untwist` | [npm package](crates/untwist-wasm/npm/README.md) |
| Rust | `cargo add untwist` | [docs.rs](https://docs.rs/untwist) |
| AI agents (MCP) | `claude mcp add untwist -- npx -y untwist-mcp@latest` | [MCP server](docs/mcp.md) |

## More

- [What Untwist guarantees](docs/guarantees.md)
- [Known differences and gaps](docs/known-divergences.md)
- [Remove polyfills](docs/modern.md), [add types](docs/types.md), [restore Svelte and Solid components](docs/restore.md)
- [Build and test](docs/development.md)
- [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE-MIT) or [Apache 2.0](LICENSE-APACHE), at your option. Untwist is a reimplementation of
[webcrack](https://github.com/j4k0xb/webcrack); see [NOTICE](NOTICE) for credits.
