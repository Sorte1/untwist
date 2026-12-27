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
three need a release build and node and are not run by CI on pull requests.

The nightly workflow (`.github/workflows/nightly.yml`) runs:

- `obf-options` on ten matrices, each against its `EXPECT` and `BASELINE`;
- the option sweep against `tools/obfuscated/EXPECT` and the BLA sweep against its `EXPECT`;
- the Svelte and Solid restore harnesses against their `EXPECT`s;
- the release-only test groups and the tests that read the generated 5 MB bundles, with an
  instruction limit for the webpack one;
- the binaries build, and `fresh-install`, which builds the CLI without `Cargo.lock` the way
  `cargo install` does.

It must have passed on the commit you are about to tag, or on one that differs from it only by the
version bump. The schedule runs once a day, so start it by hand after the last merge:
`gh workflow run nightly.yml --ref main`. Each check must end with 0 failed and 0 unexpected-pass,
and a `BASELINE` that moved is refreshed in its own PR.

Right after the tag, start the next release's stage-work budget: copy `benches/stage-work.tsv`
as it stands at the tag to `benches/stage-work-release.tsv` with a first line
`# vX.Y.Z: benches/stage-work.tsv at the tag` and no `waive` lines, in its own PR.

## Steps

```sh
cargo xtask bump X.Y.Z
git commit -am "chore: release X.Y.Z"
git tag vX.Y.Z
git push --follow-tags
```

`cargo xtask bump` sets the version in `Cargo.toml`, the internal version pins in
`crates/*/Cargo.toml`, `Cargo.lock`, `crates/untwist-wasm/npm/package.json`,
`crates/untwist-cli/npm/package.json`, `web/package.json` and `web/package-lock.json`, and renames the CHANGELOG's Unreleased
section to `[X.Y.Z] - <today>` with a new empty Unreleased section above it. It refuses a
version that is not `MAJOR.MINOR.PATCH` or not newer than the current one. Edit the
CHANGELOG entry before committing if it needs it.

The tag runs `.github/workflows/release.yml`:

1. **verify** runs no tests itself. It checks the tag with `cargo xtask check-version vX.Y.Z`
   and stops the release unless all of these hold:
   - the tagged commit is on `main` (an ancestor of `origin/main`);
   - the `test` job of the CI workflow passed on that exact commit. A CI run that is still
     going is waited for, up to 90 minutes.
   - the `UNTWIST_RELEASE_SIGNING_KEY` secret is set and belongs to the public key in
     `crates/untwist-cli/release-key.pub` (see [One-time setup](#one-time-setup)).
2. **crates** publishes every publishable crate with `cargo publish --workspace`.
3. **npm** builds the wasm package and publishes `untwist` with provenance.
4. **binaries** builds the CLI (`.github/workflows/binaries.yml`) for x86_64 and aarch64 Linux
   (glibc, built on Ubuntu 22.04), x86_64 and aarch64 macOS and x86_64 Windows, and runs each
   one that the runner can execute on a small input.
5. **sign** signs each archive's `.sha256` file with the release key (Ed25519,
   `.github/scripts/release-signing.sh`), giving `<archive>.sha256.sig`.
6. **web** deploys the site to production.
7. **github-release** creates the GitHub release as a draft with the CHANGELOG section as its
   notes, attaches the library collection and the five CLI archives
   (`untwist-vX.Y.Z-<target>.tar.gz`, `.zip` for Windows) with their `.sha256` and `.sha256.sig`
   files, and then publishes it, so `releases/latest` never names a release without archives.
8. **npm-mcp** records the SHA-256 of the five CLI archives and of the binary inside each in
   `crates/untwist-cli/npm/checksums.json` and publishes the `untwist-mcp` launcher
   (`npx -y untwist-mcp@latest`, see `docs/mcp.md`).

The publish jobs skip a version that is already published, so a failed run can be rerun. A CLI
archive that is already attached is never replaced: when a rerun builds an archive whose bytes
differ from the attached one, github-release fails, because the launcher's `checksums.json` and the
signatures pin the published bytes. Rerun only the failed jobs (that reuses the first attempt's
archives), or tag a new version.

If verify stops because CI failed on the release commit, or never ran on it (a newer push to
`main` cancels a CI run that has not started), rerun that CI run with `gh run rerun <run id>`
and, once `test` passes, rerun the release.

## After the release

Install the published CLI the way a user does, without `--locked`:

```sh
cargo install untwist-cli --version X.Y.Z --root "$(mktemp -d)"
```

Run the installed binary with `--version` and on a small file. CI and the release build use
`Cargo.lock` and a plain `cargo install` does not: 0.10.0 passed every check and could not be
installed. The release is done when this works. If it fails, fix it and tag a patch version.

## One-time setup

Publishing uses trusted publishing (OIDC); the repository stores no crates.io or npm token.

- **crates.io.** For each published crate (`untwist`, `untwist-cli`, `untwist-core`,
  `untwist-deobfuscate`, `untwist-eval`, `untwist-jsx`, `untwist-libraries-core`,
  `untwist-libraries-corejs`, `untwist-rename`, `untwist-restore`, `untwist-solid`,
  `untwist-svelte`, `untwist-types`, `untwist-unminify`, `untwist-unpack`, `untwist-regress`):
  the crate's page › Settings › Trusted Publishing › Add, with repository owner `Sorte1`,
  repository `untwist` and workflow `release.yml`.
- **npm.** On npmjs.com, packages `untwist` and `untwist-mcp` › Settings › Trusted Publisher ›
  GitHub Actions, with organization or user `Sorte1`, repository `untwist` and workflow filename
  `release.yml`.
- **New crates and packages.** Trusted publishing can only be set up for a crate or npm package
  that already exists, so the first version of a new one is published by hand with a token. If
  the release's crates or npm-mcp job fails for that reason, publish from the tagged commit:
  `cargo publish --workspace` with a crates.io token (it fails on the crates already published;
  add `--exclude <name>` for each of them), or, for `untwist-mcp`, download the five CLI archives
  of the release into a folder and in `crates/untwist-cli/npm` run
  `node scripts/checksums.mjs <folder> vX.Y.Z checksums.json`, copy `LICENSE-MIT` and
  `LICENSE-APACHE` from the repository root, `npm test` and `npm publish --access public`.
  Then add the trusted publisher as above and rerun the failed jobs, which skip what is already
  published. For 0.7.0 this applies to `untwist-restore`, `untwist-solid`, `untwist-svelte` and
  `untwist-mcp`.
- **Cloudflare.** The `CLOUDFLARE_API_TOKEN` and `CLOUDFLARE_ACCOUNT_ID` repository secrets,
  and the Pages project `untwist` with production branch `main` (see `web/DEPLOY.md`).
- **Release signing key.** `untwist update` and the MCP server's auto-update install only an
  archive whose `.sha256` file carries an Ed25519 signature by the key whose public half is
  compiled into the running binary (`crates/untwist-cli/release-key.pub`). Create the key pair
  once, offline, on a machine you trust:

  ```sh
  umask 077
  openssl genpkey -algorithm ed25519 -out untwist-release.pem
  openssl pkey -in untwist-release.pem -pubout -outform DER | tail -c 32 | od -An -v -tx1 | tr -d ' \n' > crates/untwist-cli/release-key.pub
  gh secret set UNTWIST_RELEASE_SIGNING_KEY < untwist-release.pem
  ```

  Commit `release-key.pub` (64 hex digits) before the next tag; the binaries of that release
  are the first to check signatures. Keep `untwist-release.pem` offline (a password manager or an
  encrypted backup), never in the repository, and delete the working copy once the secret is set.
  The release fails in verify while the secret is missing or does not match the committed public
  key. Rotating the key means committing the new public key and setting the new secret; binaries
  built before carry the old key and refuse updates signed by the new one, so their users update
  by hand once. If the private key leaks, rotate it, and say in the next release notes that
  earlier binaries must be updated by hand.
