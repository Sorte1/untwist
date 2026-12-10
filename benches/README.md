# Benchmarks

Benchmarks and memory probes. Figures depend on the machine and move by a few percent between runs,
so read them as the shape of the cost, not exact values.

## Criterion

```sh
cargo bench -p untwist                    # unminify and deobfuscate groups
cargo bench -p untwist -- deobfuscate     # one group
cargo bench -p untwist-eval --bench decode
```

`crates/untwist/benches/unminify.rs` times the pipeline over small, medium and large fixtures, with
unminify only and with the full deobfuscator. `crates/untwist-eval/benches/decode.rs` times the
string-array decoder's instantiate, rotate and read steps. Reports land in `target/criterion/`.

## Against the reference deobfuscator

`baseline-reference.json` holds the reference deobfuscator's wall-clock time in milliseconds,
Node startup included, for each file under `fixtures/reference/`. With a built clone in `reference/`
(or wherever `UNTWIST_REFERENCE_DIR` points):

```sh
cargo xtask bench-baseline                                # rewrite the baseline
cargo build --release -p untwist-cli --features test-hooks
cargo xtask bench-compare [filter]                        # speedup table, 20 runs per file
```

## Memory

- `cargo bench -p untwist --bench memory -- <file.js> [--deobfuscate | --floor | --nodes]` prints
  the counting allocator's peak for one input.
- `cargo bench --no-run -p untwist-cli --features peak-probe --bench peak` builds the CLI with a
  resident-memory probe that prints a `peak` line on stderr.
- `benches/peak.sh <rounds> <label=binary>... -- <untwist args...>` runs probe binaries under
  several malloc policies; `benches/rss-split.sh <binary> <args...>` splits the peak into heap,
  anonymous and file-backed memory.

## Work per stage (CI guard)

`cargo xtask stage-work` runs a fixed set of repository fixtures through the pipeline under
callgrind and counts the instructions spent in each stage (parse, prepare, deobfuscate, unminify,
cleanup, print and the rest), summed over the inputs. Instruction counts do not depend on machine
load, so the check is exact enough to run on every pull request. It fails when a stage grows by more
than 2% (and more than 2 million instructions) over `benches/stage-work.tsv`, naming the stage, the
delta and the input that grew most. A stage that appears or disappears also fails.

The CI job `stage-work` measures on GitHub's runner image and uploads what it measured as the
artifact `stage-work-baseline`. Counts depend on the toolchain and the C library, so the committed
baseline comes from that job, not from a local run. To accept a change in work on purpose:

```sh
gh run download <run id> -n stage-work-baseline -D /tmp/stage-work
cp /tmp/stage-work/stage-work.tsv benches/stage-work.tsv   # commit it with the reason
```

The same run also checks each stage against `benches/stage-work-release.tsv`, the counts at the
last release tag, so growth that slips under 2% per pull request cannot add up: a stage fails
when it has grown more than 5% (and more than 2 million instructions) since the release. Growth
that is intended is accepted with a line in that file naming the stage, the extra percent, the
pull request and the reason, tab-separated:

```text
waive	prepare	+3%	#700	js-confuser masked getters
```

Waivers for a stage add up. The release steps in `RELEASING.md` reset the file at each tag.
A run with `--against` skips this check.

To compare two local builds instead (needs `valgrind`):

```sh
cargo xtask stage-work --write /tmp/before.tsv     # on main
cargo xtask stage-work --against /tmp/before.tsv   # on the branch
```

Fuzzing is described in [`fuzz/README.md`](../fuzz/README.md).
