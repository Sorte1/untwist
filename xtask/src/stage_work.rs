use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use anyhow::{bail, Context, Result};

pub const BASELINE: &str = "benches/stage-work.tsv";
pub const RELEASE: &str = "benches/stage-work-release.tsv";
const RELEASE_TOLERANCE_PERCENT: f64 = 5.0;
const WAIVER: &str = "waive";
const BOUNDARY: &str = "untwist_stage_boundary";
const OUT_NAME: &str = "callgrind.out";
const SETUP: &str = "setup";
const TOLERANCE_PERCENT: f64 = 2.0;
const NOISE_FLOOR: u64 = 2_000_000;
const UPDATE_HINT: &str = "if the extra work is intended, take stage-work.tsv from the CI job's \
stage-work-baseline artifact (gh run download <run id> -n stage-work-baseline) and commit it as \
benches/stage-work.tsv with the reason";

pub const FIXTURES: &[(&str, &str)] = &[
    (
        "default",
        "fixtures/obfuscator-io/preset-high--functions-1.js",
    ),
    (
        "unsafe",
        "fixtures/obfuscator-io/preset-high--functions-1.js",
    ),
    (
        "default",
        "fixtures/obfuscator-io/encoding-rc4--control-1.js",
    ),
    (
        "default",
        "fixtures/js-confuser/preset-medium--control-1.js",
    ),
    ("unsafe", "fixtures/js-confuser/preset-medium--control-1.js"),
    ("default", "fixtures/libraries/core-js/webpack5.none.js"),
    (
        "unsafe",
        "fixtures/bundle-matrix/corejs/rollup4-cjs29-iife+obf-cff/index.js",
    ),
    (
        "default",
        "fixtures/unpack-bundlers/parcel/min-parcel-hoist.js",
    ),
    ("default", "fixtures/jsx/classic.js"),
];

#[derive(clap::Args)]
pub struct Request {
    #[arg(long, help = "rewrite benches/stage-work.tsv from this run")]
    pub update: bool,
    #[arg(long, help = "also write this run's counts to this file")]
    pub write: Option<PathBuf>,
    #[arg(
        long,
        help = "compare against this file instead of benches/stage-work.tsv"
    )]
    pub against: Option<PathBuf>,
    #[arg(
        long,
        help = "a built stage_work example; built with the ci profile when absent"
    )]
    pub runner: Option<PathBuf>,
}

type Rows = BTreeMap<(String, String, String), u64>;

pub fn run(root: &Path, request: &Request) -> Result<()> {
    let started = Instant::now();
    let runner = match &request.runner {
        Some(path) => path.clone(),
        None => build_runner(root)?,
    };
    let rows = measure(root, &runner)?;
    if let Some(path) = &request.write {
        write_rows(path, &rows)?;
    }
    if request.update {
        write_rows(&root.join(BASELINE), &rows)?;
        println!("{}", table(&totals(&rows), &BTreeMap::new()));
        println!("wrote {BASELINE} in {:.1?}", started.elapsed());
        return Ok(());
    }
    let against = request
        .against
        .clone()
        .unwrap_or_else(|| root.join(BASELINE));
    let text =
        std::fs::read_to_string(&against).with_context(|| format!("read {}", against.display()))?;
    let baseline = decode(&text)?;
    println!("{}", table(&totals(&rows), &totals(&baseline)));
    let mut failures = regressions(&rows, &baseline);
    if request.against.is_none() {
        failures.extend(since_release(root, &rows)?);
    }
    println!("stage work measured in {:.1?}", started.elapsed());
    if failures.is_empty() {
        return Ok(());
    }
    bail!("{}\n{UPDATE_HINT}", failures.join("\n"))
}

fn since_release(root: &Path, rows: &Rows) -> Result<Vec<String>> {
    let path = root.join(RELEASE);
    let text =
        std::fs::read_to_string(&path).with_context(|| format!("read {}", path.display()))?;
    let release = Release::decode(&text)?;
    let (now, then) = release.shared(rows);
    println!(
        "since the last release (limit +{RELEASE_TOLERANCE_PERCENT}% per stage plus waivers):\n{}",
        table(&totals(&now), &totals(&then))
    );
    for note in release.unmatched(rows) {
        println!("{note}");
    }
    Ok(release.regressions(rows))
}

#[derive(Debug, PartialEq)]
struct Waiver {
    stage: String,
    percent: f64,
    pr: String,
}

struct Release {
    rows: Rows,
    waivers: Vec<Waiver>,
}

fn waiver(line: &str) -> Result<Waiver> {
    let parts: Vec<&str> = line.split('\t').collect();
    let [_, stage, percent, pr, reason] = parts.as_slice() else {
        bail!(
            "bad waiver in {RELEASE} (want waive<TAB>stage<TAB>percent<TAB>#PR<TAB>reason): {line}"
        );
    };
    let percent: f64 = percent
        .trim_start_matches('+')
        .trim_end_matches('%')
        .parse()
        .with_context(|| format!("bad percent in {RELEASE}: {line}"))?;
    if !pr.starts_with('#')
        || pr.len() < 2
        || reason.trim().is_empty()
        || !(percent.is_finite() && percent > 0.0)
    {
        bail!(
            "a waiver in {RELEASE} names a stage, a positive percent, a #PR and a reason: {line}"
        );
    }
    Ok(Waiver {
        stage: stage.to_string(),
        percent,
        pr: pr.to_string(),
    })
}

impl Release {
    fn decode(text: &str) -> Result<Self> {
        let (waived, measured): (Vec<&str>, Vec<&str>) = text
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
            .partition(|line| line.split('\t').next() == Some(WAIVER));
        Ok(Self {
            rows: decode(&measured.join("\n"))?,
            waivers: waived.into_iter().map(waiver).collect::<Result<_>>()?,
        })
    }

    fn limit(&self, stage: &str) -> (f64, Vec<&str>) {
        let waived: Vec<&Waiver> = self.waivers.iter().filter(|w| w.stage == stage).collect();
        let extra: f64 = waived.iter().map(|w| w.percent).sum();
        let prs = waived.iter().map(|w| w.pr.as_str()).collect();
        (RELEASE_TOLERANCE_PERCENT + extra, prs)
    }

    fn shared(&self, rows: &Rows) -> (Rows, Rows) {
        (
            only_keys_of(rows, &self.rows),
            only_keys_of(&self.rows, rows),
        )
    }

    fn unmatched(&self, rows: &Rows) -> Vec<String> {
        let (now, then) = (fixtures(rows), fixtures(&self.rows));
        let added = now.difference(&then).map(|(path, lane)| {
            format!("fixture {path} {lane}: not in {RELEASE}, left out of the release comparison")
        });
        let removed = then.difference(&now).map(|(path, lane)| {
            format!("fixture {path} {lane}: in {RELEASE} but no longer measured, left out of the release comparison")
        });
        added.chain(removed).collect()
    }

    fn regressions(&self, rows: &Rows) -> Vec<String> {
        let (rows, then_rows) = self.shared(rows);
        let (now, then) = (totals(&rows), totals(&then_rows));
        now.iter()
            .filter_map(|(stage, &count)| {
                let base = *then.get(stage)?;
                let (limit, prs) = self.limit(stage);
                let over = count > base.saturating_add(NOISE_FLOOR) && percent(count, base) > limit;
                over.then(|| {
                    format!(
                        "stage {stage}: {base} -> {count} instructions since the last release ({:+.1}%, limit +{limit:.1}%{}){}; add a waiver line to {RELEASE} naming the PR if the growth is intended",
                        percent(count, base),
                        waived_by(&prs),
                        worst_input(&rows, &then_rows, stage)
                    )
                })
            })
            .collect()
    }
}

fn only_keys_of(rows: &Rows, other: &Rows) -> Rows {
    rows.iter()
        .filter(|(key, _)| other.contains_key(*key))
        .map(|(key, &count)| (key.clone(), count))
        .collect()
}

fn fixtures(rows: &Rows) -> BTreeSet<(&str, &str)> {
    rows.keys()
        .map(|(path, lane, _)| (path.as_str(), lane.as_str()))
        .collect()
}

fn waived_by(prs: &[&str]) -> String {
    match prs {
        [] => String::new(),
        prs => format!(" with waivers {}", prs.join(" ")),
    }
}

fn write_rows(path: &Path, rows: &Rows) -> Result<()> {
    std::fs::write(path, encode(rows)).with_context(|| format!("write {}", path.display()))
}

fn build_runner(root: &Path) -> Result<PathBuf> {
    let status = Command::new(std::env::var("CARGO").unwrap_or_else(|_| "cargo".into()))
        .current_dir(root)
        .args([
            "build",
            "--profile",
            "ci",
            "-p",
            "untwist",
            "--example",
            "stage_work",
        ])
        .status()
        .context("build the stage_work example")?;
    if !status.success() {
        bail!("building the stage_work example failed");
    }
    let target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| root.join("target"));
    Ok(target.join("ci").join("examples").join("stage_work"))
}

fn measure(root: &Path, runner: &Path) -> Result<Rows> {
    let scratch = tempfile::tempdir().context("a scratch dir")?;
    let out_file = scratch.path().join(OUT_NAME);
    let output = Command::new("valgrind")
        .current_dir(root)
        .arg("--tool=callgrind")
        .arg(format!("--callgrind-out-file={}", out_file.display()))
        .arg(format!("--dump-before={BOUNDARY}"))
        .args([
            "--dump-instr=no",
            "--compress-strings=no",
            "--compress-pos=no",
        ])
        .arg(runner)
        .args(FIXTURES.iter().map(|(lane, path)| format!("{lane}:{path}")))
        .output()
        .context("run valgrind (install it: apt-get install valgrind)")?;
    if !output.status.success() {
        bail!(
            "the stage_work run failed:\n{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let labels = labels(&String::from_utf8_lossy(&output.stdout))?;
    let dumps = dumps(scratch.path(), labels.len())?;
    let mut rows = Rows::new();
    for (key, instructions) in labels.into_iter().zip(dumps) {
        *rows.entry(key).or_default() += instructions;
    }
    Ok(rows)
}

fn labels(stdout: &str) -> Result<Vec<(String, String, String)>> {
    stdout
        .lines()
        .map(|line| {
            let mut parts = line.split('\t');
            match (parts.next(), parts.next(), parts.next(), parts.next()) {
                (Some(path), Some(lane), Some(stage), None) => {
                    Ok((path.to_string(), lane.to_string(), stage.to_string()))
                }
                _ => bail!("unexpected stage_work line: {line}"),
            }
        })
        .collect()
}

fn dumps(dir: &Path, count: usize) -> Result<Vec<u64>> {
    (1..=count)
        .map(|part| {
            let path = dir.join(format!("{OUT_NAME}.{part}"));
            let text = std::fs::read_to_string(&path)
                .with_context(|| format!("read {}", path.display()))?;
            total_of(&text).with_context(|| format!("no totals in {}", path.display()))
        })
        .collect()
}

fn total_of(dump: &str) -> Option<u64> {
    dump.lines()
        .find_map(|line| {
            line.strip_prefix("totals:")
                .or(line.strip_prefix("summary:"))
        })
        .and_then(|count| count.split_whitespace().next()?.parse().ok())
}

fn totals(rows: &Rows) -> BTreeMap<String, u64> {
    let mut sums = BTreeMap::new();
    for ((_, _, stage), instructions) in rows {
        if stage != SETUP {
            *sums.entry(stage.clone()).or_default() += instructions;
        }
    }
    sums
}

fn encode(rows: &Rows) -> String {
    rows.iter()
        .map(|((path, lane, stage), count)| format!("{path}\t{lane}\t{stage}\t{count}\n"))
        .collect()
}

fn decode(text: &str) -> Result<Rows> {
    let mut rows = Rows::new();
    for line in text.lines().filter(|line| !line.trim().is_empty()) {
        let parts: Vec<&str> = line.split('\t').collect();
        let [path, lane, stage, count] = parts.as_slice() else {
            bail!("bad {BASELINE} line: {line}");
        };
        let count = count
            .parse()
            .with_context(|| format!("bad count in {BASELINE}: {line}"))?;
        rows.insert(
            (path.to_string(), lane.to_string(), stage.to_string()),
            count,
        );
    }
    Ok(rows)
}

fn percent(now: u64, then: u64) -> f64 {
    (now as f64 - then as f64) * 100.0 / then.max(1) as f64
}

fn grew(now: u64, then: u64) -> bool {
    now > then.saturating_add(NOISE_FLOOR) && percent(now, then) > TOLERANCE_PERCENT
}

fn regressions(rows: &Rows, baseline: &Rows) -> Vec<String> {
    let (now, then) = (totals(rows), totals(baseline));
    let mut failures = Vec::new();
    for (stage, &count) in &now {
        match then.get(stage) {
            None => failures.push(format!(
                "stage {stage}: {count} instructions, not in {BASELINE}"
            )),
            Some(&base) if grew(count, base) => failures.push(format!(
                "stage {stage}: {base} -> {count} instructions ({:+.1}%, limit +{TOLERANCE_PERCENT}%){}",
                percent(count, base),
                worst_input(rows, baseline, stage)
            )),
            Some(_) => {}
        }
    }
    for stage in then.keys().filter(|stage| !now.contains_key(*stage)) {
        failures.push(format!("stage {stage}: in {BASELINE} but no longer run"));
    }
    failures
}

fn worst_input(rows: &Rows, baseline: &Rows, stage: &str) -> String {
    rows.iter()
        .filter(|((_, _, row_stage), _)| row_stage == stage)
        .map(|(key, &count)| {
            let base = baseline.get(key).copied().unwrap_or(0);
            (count.saturating_sub(base), key, base, count)
        })
        .max_by_key(|(growth, ..)| *growth)
        .map(|(_, (path, lane, _), base, count)| {
            format!(
                "; most on {path} {lane}: {base} -> {count} ({:+.1}%)",
                percent(count, base)
            )
        })
        .unwrap_or_default()
}

fn table(now: &BTreeMap<String, u64>, then: &BTreeMap<String, u64>) -> String {
    let mut out = format!(
        "{:<14} {:>16} {:>16} {:>8}\n",
        "stage", "baseline", "now", "delta"
    );
    for (stage, &count) in now {
        let (base, delta) = match then.get(stage) {
            Some(&base) => (base.to_string(), format!("{:+.2}%", percent(count, base))),
            None => ("-".to_string(), "-".to_string()),
        };
        out.push_str(&format!("{stage:<14} {base:>16} {count:>16} {delta:>8}\n"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(entries: &[(&str, &str, u64)]) -> Rows {
        entries
            .iter()
            .map(|(path, stage, count)| {
                (
                    (path.to_string(), "default".to_string(), stage.to_string()),
                    *count,
                )
            })
            .collect()
    }

    #[test]
    fn growth_past_the_tolerance_names_the_stage_and_the_input() {
        let baseline = rows(&[
            ("a.js", "deobfuscate", 100_000_000),
            ("b.js", "deobfuscate", 50_000_000),
        ]);
        let now = rows(&[
            ("a.js", "deobfuscate", 100_000_000),
            ("b.js", "deobfuscate", 60_000_000),
        ]);
        let failures = regressions(&now, &baseline);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(
            failures[0].contains("stage deobfuscate: 150000000 -> 160000000"),
            "{failures:?}"
        );
        assert!(failures[0].contains("+6.7%"), "{failures:?}");
        assert!(failures[0].contains("most on b.js default"), "{failures:?}");
    }

    #[test]
    fn growth_within_the_tolerance_or_the_noise_floor_passes() {
        let baseline = rows(&[("a.js", "print", 100_000_000), ("a.js", "jsx", 1_000_000)]);
        let now = rows(&[("a.js", "print", 101_000_000), ("a.js", "jsx", 2_500_000)]);
        assert!(regressions(&now, &baseline).is_empty());
    }

    #[test]
    fn a_new_or_vanished_stage_fails() {
        let baseline = rows(&[("a.js", "print", 10), ("a.js", "lexical", 10)]);
        let now = rows(&[("a.js", "print", 10), ("a.js", "cleanup", 10)]);
        let failures = regressions(&now, &baseline);
        assert_eq!(failures.len(), 2, "{failures:?}");
    }

    #[test]
    fn setup_work_is_not_judged() {
        let baseline = rows(&[("a.js", "setup", 10)]);
        let now = rows(&[("a.js", "setup", 900_000_000)]);
        assert!(regressions(&now, &baseline).is_empty());
    }

    #[test]
    fn the_baseline_round_trips() {
        let now = rows(&[("a.js", "print", 10), ("b.js", "parse", 20)]);
        assert_eq!(decode(&encode(&now)).expect("decodes"), now);
    }

    fn release(rows_text: &str, waivers: &str) -> Release {
        Release::decode(&format!("# v0.0.0\n{rows_text}{waivers}")).expect("decodes")
    }

    #[test]
    fn growth_since_the_release_past_five_percent_fails() {
        let then = encode(&rows(&[("a.js", "prepare", 100_000_000)]));
        let now = rows(&[("a.js", "prepare", 106_000_000)]);
        let failures = release(&then, "").regressions(&now);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(
            failures[0].contains("since the last release (+6.0%, limit +5.0%)"),
            "{failures:?}"
        );
        assert!(release(&then, "")
            .regressions(&rows(&[("a.js", "prepare", 104_000_000)]))
            .is_empty());
    }

    #[test]
    fn a_waiver_naming_a_pr_raises_its_stage_limit() {
        let then = encode(&rows(&[
            ("a.js", "prepare", 100_000_000),
            ("a.js", "print", 100_000_000),
        ]));
        let waivers = "waive\tprepare\t+3%\t#700\tnew js-confuser shapes\n";
        let now = rows(&[
            ("a.js", "prepare", 107_000_000),
            ("a.js", "print", 107_000_000),
        ]);
        let failures = release(&then, waivers).regressions(&now);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(failures[0].starts_with("stage print"), "{failures:?}");
        let more = rows(&[
            ("a.js", "prepare", 109_000_000),
            ("a.js", "print", 100_000_000),
        ]);
        let failures = release(&then, waivers).regressions(&more);
        assert!(
            failures[0].contains("limit +8.0% with waivers #700"),
            "{failures:?}"
        );
    }

    #[test]
    fn a_waiver_without_a_pr_or_a_reason_is_refused() {
        assert!(Release::decode("waive\tprepare\t3\t700\twhy\n").is_err());
        assert!(Release::decode("waive\tprepare\t3\t#700\t\n").is_err());
        assert!(Release::decode("waive\tprepare\t3\t#700\n").is_err());
    }

    #[test]
    fn a_waiver_percent_that_is_not_finite_and_positive_is_refused() {
        for percent in ["+NaN%", "+inf%", "+1e400%", "-inf%", "0%", "-3%"] {
            let line = format!("waive\tprepare\t{percent}\t#1\tx\n");
            assert!(Release::decode(&line).is_err(), "{percent}");
        }
    }

    #[test]
    fn a_fixture_added_since_the_release_does_not_count_as_growth() {
        let then = encode(&rows(&[("a.js", "prepare", 100_000_000)]));
        let now = rows(&[
            ("a.js", "prepare", 100_000_000),
            ("b.js", "prepare", 50_000_000),
        ]);
        let release = release(&then, "");
        assert!(release.regressions(&now).is_empty());
        assert_eq!(
            release.unmatched(&now),
            vec![format!(
                "fixture b.js default: not in {RELEASE}, left out of the release comparison"
            )]
        );
    }

    #[test]
    fn a_fixture_removed_since_the_release_does_not_hide_growth() {
        let then = encode(&rows(&[
            ("a.js", "prepare", 100_000_000),
            ("b.js", "prepare", 100_000_000),
        ]));
        let now = rows(&[("a.js", "prepare", 150_000_000)]);
        let release = release(&then, "");
        let failures = release.regressions(&now);
        assert_eq!(failures.len(), 1, "{failures:?}");
        assert!(
            failures[0].contains("100000000 -> 150000000"),
            "{failures:?}"
        );
        assert_eq!(
            release.unmatched(&now),
            vec![format!("fixture b.js default: in {RELEASE} but no longer measured, left out of the release comparison")]
        );
    }

    #[test]
    fn a_stage_missing_from_the_release_table_is_not_judged_against_it() {
        let then = encode(&rows(&[("a.js", "print", 10)]));
        let now = rows(&[("a.js", "print", 10), ("a.js", "layers", 900_000_000)]);
        assert!(release(&then, "").regressions(&now).is_empty());
    }

    #[test]
    fn the_committed_release_table_decodes() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let text = std::fs::read_to_string(root.join(RELEASE)).expect("the release table");
        let release = Release::decode(&text).expect("decodes");
        assert!(!release.rows.is_empty());
    }

    #[test]
    fn a_callgrind_dump_yields_its_total() {
        assert_eq!(
            total_of("events: Ir\nsummary: 1234\ntotals: 1234\n"),
            Some(1234)
        );
    }
}
