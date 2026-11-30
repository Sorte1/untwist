# Releasing

A release puts the same version on crates.io, npm and https://untwist.dev. It starts from a
`vX.Y.Z` tag; nothing else deploys the site to production.

## Before tagging

`cargo xtask bundle-matrix` checks every bundler variant in `fixtures/bundle-matrix/` (unpack
recognised, module count, machinery left, node behaviour) in three lanes. It needs a release
build and `npm ci --prefix tools/bundle-matrix --ignore-scripts`, takes about a minute with
`--jobs 16` and is too slow for CI with a debug build, so run it before a release. It must end
with 0 failed and 0 unexpected-pass.

`cargo xtask obf-matrix` runs every file in `fixtures/obfuscated/` and `fixtures/real-shapes/`
(and the obfuscator.io, corpus-npm and deobfuscate-gaps files) through both lanes, four rename
modes and three output forms, and checks that each cell runs, decodes, unpacks and never leaves
more residue in `--unsafe` than in the default lane. `cargo xtask obf-options` and
`cargo xtask obf-options --dir fixtures/obfuscator-versions` check the option and version
matrices; write `--baseline` to a scratch file and compare it with the dir's `BASELINE`. All
three need a release build and node and are not run by CI on pull requests; the nightly
workflow (`.github/workflows/nightly.yml`) runs `obf-options` on the three matrices with their
`BASELINE`s, the option sweep against `tools/obfuscated/EXPECT`, the BLA sweep against its
`EXPECT`, the Svelte and Solid restore harnesses against their `EXPECT`s and the binaries build.
Check that its last run on `main` passed before tagging. Each must end with 0 failed and
0 unexpected-pass, and a `BASELINE` that moved is refreshed in its own PR.

## Steps

```sh
cargo xtask bump X.Y.Z
git commit -am "chore: release X.Y.Z"
git tag vX.Y.Z
git push --follow-tags
```

`cargo xtask bump` sets the version in `Cargo.toml`, the internal version pins in
`crates/*/Cargo.toml`, `Cargo.lock`, `crates/untwist-wasm/npm/package.json`,
`web/package.json` and `web/package-lock.json`, and renames the CHANGELOG's Unreleased
section to `[X.Y.Z] - <today>` with a new empty Unreleased section above it. It refuses a
version that is not `MAJOR.MINOR.PATCH` or not newer than the current one. Edit the
CHANGELOG entry before committing if it needs it.

The tag runs `.github/workflows/release.yml`:

1. **verify** runs no tests itself. It checks the tag with `cargo xtask check-version vX.Y.Z`
   and stops the release unless both of these hold:
   - the tagged commit is on `main` (an ancestor of `origin/main`);
   - the `test` job of the CI workflow passed on that exact commit. A CI run that is still
     going is waited for, up to 90 minutes.
2. **crates** publishes every publishable crate with `cargo publish --workspace`.
3. **npm** builds the wasm package and publishes `untwist` with provenance.
4. **binaries** builds the CLI (`.github/workflows/binaries.yml`) for x86_64 and aarch64 Linux
   (glibc, built on Ubuntu 22.04), x86_64 and aarch64 macOS and x86_64 Windows, and runs each
   one that the runner can execute on a small input.
5. **web** deploys the site to production.
6. **github-release** creates the GitHub release with the CHANGELOG section as its notes and
   attaches the library collection and the five CLI archives (`untwist-vX.Y.Z-<target>.tar.gz`,
   `.zip` for Windows) with their `.sha256` files.
7. **npm-mcp** records the SHA-256 of the five CLI archives in `crates/untwist-cli/npm/checksums.json`
   and publishes the `untwist-mcp` launcher (`npx -y untwist-mcp@latest`, see `docs/mcp.md`).

The publish jobs skip a version that is already published, so a failed run can be rerun.

If verify stops because CI failed on the release commit, or never ran on it (a newer push to
`main` cancels a CI run that has not started), rerun that CI run with `gh run rerun <run id>`
and, once `test` passes, rerun the release.

## One-time setup

Publishing uses trusted publishing (OIDC); the repository stores no crates.io or npm token.

- **crates.io.** For each published crate (`untwist`, `untwist-cli`, `untwist-core`,
  `untwist-deobfuscate`, `untwist-eval`, `untwist-jsx`, `untwist-rename`, `untwist-unminify`,
  `untwist-unpack`, `untwist-regress`): the crate's page › Settings › Trusted Publishing ›
  Add, with repository owner `Sorte1`, repository `untwist` and workflow `release.yml`.
- **npm.** On npmjs.com, package `untwist` › Settings › Trusted Publisher › GitHub Actions,
  with organization or user `Sorte1`, repository `untwist` and workflow filename `release.yml`.
- **Cloudflare.** The `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` repository secrets,
  and the Pages project `untwist` with production branch `main` (see `web/DEPLOY.md`).
