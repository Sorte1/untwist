# The JSON report

`untwist --report json` prints one JSON object on stdout. [`report.schema.json`](report.schema.json)
is its JSON Schema (draft 2020-12), and `crates/untwist-cli/tests/report_schema.rs` checks the
report of several runs against it: a decoded input, a run with `--types`, a budget and parse
errors, a bundle written with `-o`, a run with a library collection, and a run with
`--view-split`.

## Version

Every report carries `schema_version`, an integer, now `1`.

- A change that only adds a field, or adds a value to a string that is not an enum in the schema,
  keeps the version. Read reports with a parser that ignores fields it does not know.
- Removing or renaming a field, changing its type or its meaning, making an optional field
  required or the other way round, or adding a value to an enum (`origin`, `reason`, `mode`)
  raises the version.
- The schema in the repository always describes the current report exactly: it rejects unknown
  fields, so a field added without the schema fails the test. A report of an older version is
  checked against the schema of the release that wrote it.
- Optional fields are left out rather than written as `null` or empty; `budget.max_memory` and
  `budget.timeout` are `null` when there is no limit.
- `budget.memory_peak` can differ by a few kilobytes when the same inputs are given in another
  order (1,600 bytes with three core-js files). The number of threads does not change it.
- Times (`*_ms`, `budget.timeout` in seconds) and `stats` vary from run to run. Pass and stage
  names, note texts and `stop` reasons are not part of the schema and may change in any release.

## View split

With `--view-split DIR` the report carries `view_split`, the same object `DIR/index.json` holds:
the real output it cuts (`output`, a path or `stdout`), its `shape` (`module-table` or
`statements`), its `lines` and `bytes`, and `units`. The units tile the output in order: each
gives 1-based inclusive `start_line`/`end_line`, the byte range `start_byte`..`end_byte` (end
exclusive), its `kind` (`runtime`, `prelude`, `module`, `segment`, `epilogue`), its `origin`
(`bundler`, `library`, `unmatched`) and the unit `file` under `DIR`. A module of a module table
has its `id`; a unit may have a `name` (a Rollup commonjs wrapper's stem or the first name it
declares). `library` is set when one package's matched functions cover at least 60% of the unit's
bytes, or when at least 8 matched functions and 90% of those in the unit are that package; it
gives `coverage_percent` and `functions`. `unmatched` means no package was matched: the program's
own code or a library the collection does not know. The unit files are a view: they do not run
on their own.

Builds with the `test-hooks` feature also write `refusal_span` and a per-stage `work` list; release
builds never do.

## Library candidates

`library_candidates` lists the npm package names the inputs mention that no reported library
matched: `node_modules/<name>/` paths (webpack module ids, esbuild comments, source map paths)
and `/*! name v1.2.3` license banners. It is computed locally from the input text and only
printed; nothing is sent anywhere. A name here is a package the collection may not hold yet, or
one whose version or build the collection does not match. Paste the list into an issue to
suggest a package.
