# tools/obfuscated

Generators for the javascript-obfuscator fixtures. Install the pinned packages first:

```sh
npm ci --prefix tools/obfuscated
```

| Script | What it does |
|---|---|
| `gen.mjs` | writes `fixtures/obfuscated/` |
| `matrix.mjs` | writes `fixtures/obfuscator-io/`: every option alone, pairs of the high-impact options, the four presets |
| `relayer.mjs` | writes `fixtures/obfuscator-relayer/`: the same options applied one to four times |
| `versions*.mjs` | writes `fixtures/obfuscator-versions/` across older javascript-obfuscator lines |
| `sweep.mjs` | the option sweep release gate below; writes nothing into the repository |

## sweep.mjs

The sweep checks that every javascript-obfuscator 5 option combination goes through Untwist. It
reads the option list and each option's values from the package's own typings (`IOptions.d.ts` and
the enums it names), drops the options that do not change code (source maps, logging, seed and the
like), and splits thresholds into 0, 0.5 and 1, encodings into every subset, and the other numbers
and lists into a few values each. It asks the obfuscator which pairs of values it rejects, then
builds a pairwise covering array over the rest, adds the four presets and some seeded random full
combinations, and applies each one once, twice and three times over (the same options on every
layer, and mixed options per layer) to the matrix sources and `console.log("test")`.

For each case it runs node on the obfuscated file and skips the case when that does not print what
the source prints (the obfuscator broke it, most often through `renameProperties` or a
self-defending check that a later layer reformatted), when the input to a layer is over
`--max-layer-input` bytes (100 KB) or when a layer's output is over `--max-bytes` (600 KB). A
file that `disableConsoleOutput` silences counts when, run again with the console methods made
read-only so the silencing cannot take hold, it prints what the source prints. A file that a
`disableConsoleOutput` layer should silence but that prints what the source prints is run once more
with the console methods watched, and is skipped as `console-disable-broken` when it assigns none of
them: a later layer broke the protection (most often `renameProperties` renaming the keys of the
object the callback reads its method names from), so it does nothing and there is no working
protection to remove. Every node run preloads a `document`
on `example.com`, so the domain lock passes and stays testable. A file with debug protection on an
interval never exits, so for those node runs stop after `--hang-timeout` seconds instead of
`--timeout`, and the output must print the same and keep running. Several layers of debug or
self-defending protection can keep a working file busy for longer than that before its next line, so
a run that is cut off while everything it printed is still a prefix of the expected output is
repeated once with a budget of `--slow-cpu` seconds of CPU time (60) instead of a wall-clock limit,
so the load of the machine does not decide, and that run counts. A file that uses up the budget
before its last line is skipped as `obfuscated-too-slow`, not as broken. Then it runs Untwist in both lanes
with `--report json`, runs node on each output, and looks for leftover machinery: Untwist run again
with `--unsafe` on the output must find no string array, decoder, wrapper, self-defending, debug
protection or console code, and the output must hold none of the protection fingerprints (string
array function, rotator, base64 and rc4 decoders, the `(((.+)+)+)+$` check, `debu`/`gger`,
console method lists, the domain list, call controllers, the global-object getter).

- `--unsafe` passes when the output prints what the source prints and nothing is left. An output
  that prints and ends like its silenced input, but prints what the source prints with the console
  methods made read-only, fails as `console-disable-left`: the console-disable protection it kept
  still silences it. An output that prints what the source prints but never exits, like its input,
  fails as `machinery-left`. Any other output fails as `output-differs`, or as `output-hangs` when it
  is cut in the middle of the right text.
  Where a file that never exits needed the `--slow-cpu` budget, its output gets the same budget.
- The default lane passes when the output prints what the source or the obfuscated file prints and
  nothing is left, or when something is left and a note from a machinery pass names the premise it
  was kept for (code that may hold the global object, code from text, a replaced built-in, the
  outside-code premise, a self-defending check that would hang the reformatted output).
  `summary.json` counts those as `kept`. A bare "decoder machinery kept" or "a reference survives"
  note does not count.
- A default output that is as silent as its silenced input is run again with the console methods
  read-only, and fails as `silenced-output-differs` when it does not print what the source prints.
- When a silenced file and its default output end differently (one runs out of heap or time), both
  are compared again in the same way. The output passes only when both then print
  what the source prints and end as they should, and its own normal run ends too.
- A default lane is `not-judged`, which is neither a pass nor a failure, as `neither-ends` when one
  normal run ends out of time and the other out of heap, and as `output-too-slow` when the output
  uses up the CPU budget in the middle of the right text and the input needed more than a third of
  that budget itself. When the output's read-only run prints everything within half the budget, a
  normal run that is cut fails instead. Both kinds are run once more with larger limits (three times
  the CPU budget) before they count. `input-differs`, an input that does not print the source's text
  with the console methods read-only, is only a guard for stored inputs: a fresh input like that is
  skipped earlier as `obfuscated-differs`. `summary.json` counts all of these as `notJudged`, with
  the count of each reason, and the lanes that passed only in that second run as `passedInRerun`;
  `--expect` names them.

Build Untwist and run the whole sweep inside one run slot:

```sh
CARGO_TARGET_DIR=$HOME/.cache/untwist-targets/ox1 untwist-build-slot cargo build --release -p untwist-cli
UNTWIST_BIN=$HOME/.cache/untwist-targets/ox1/release/untwist untwist-run-slot node tools/obfuscated/sweep.mjs
```

Results go to `~/.cache/untwist-tmp/ox1/run` (`--out DIR`): `plan.json` holds the option domains
and every combination, `results.jsonl` one row per case, `summary.json` the pass rates per lane and
layer count, and `cases/<id>/` keeps the obfuscated file, both outputs and `case.json` for every case
that failed (`--keep` keeps all of them). `--plan` prints the case count and stops, `--filter RE`
runs the cases whose id matches, `--limit N` the first N, `--random N` sets the number of random
combinations (32), `--seed N` the seed (51), `--jobs N` the worker count (10) and
`--layer-stride N` runs the layered chains for one source in N, `--expect FILE` fails the run when
a case fails in a lane that `FILE` does not list, or for another reason than listed (and names the
listed ones that now pass; a lane near a limit may list several reasons, joined with `|`), when a
lane is not judged that `FILE` does not list as `<case-id> <lane> not-judged:<reason>`, when a
case is skipped that `FILE` does not list as `<case-id> skip <reason>`, when any case ends in a
harness error, and when a listed case did not run (a case listed as `obfuscated-too-slow` needs more
than a third of the CPU budget, so either outcome is fine, but when it runs both lanes are judged); `--write-expect FILE` writes the allowed
failures and skips from the run. `--inputs DIR` with `--batch NAME` keeps the node runs of the
obfuscated files in `DIR` and uses them again, so two binaries are compared against the same input
result; an entry counts only for the same batch, file, expected output, node version, preloads, heap,
time limits and sweep code. Use a new batch name for every comparison: the runs carry the timing of
the day they were made. `--obfuscator NAME` runs the sweep on another pinned package
(`javascript-obfuscator-5.11` for 5.11.0; the default and the EXPECT list are
`javascript-obfuscator-5`, 5.9.1). `tools/obfuscated/EXPECT` is the list the
nightly workflow checks against. Node runs get a 96 MB heap and
Untwist `--max-memory 768MiB`, and at most two Untwist runs on inputs over 150 KB go at once
(`--big-jobs`), which keeps the run under the slot's 6 GB. Each case is obfuscated in a fresh node
process, because javascript-obfuscator keeps state between calls in one process, so a case gives the
same file whatever ran before it and `--filter` reproduces it. A full run of the 3,465 cases takes
about 34 minutes with 10 jobs in one run slot and peaks at about 5 GB. `--rejudge DIR` applies the
pass rules again to a finished run's `results.jsonl` and rewrites its `summary.json`.
