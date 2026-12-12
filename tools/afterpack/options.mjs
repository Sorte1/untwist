import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, relative } from "node:path";
import { EngineRefusal, HERE, PACKAGE, REPO, engineVersion, obfuscate, run, sha256 } from "./engine.mjs";

const OUT = join(REPO, "fixtures/afterpack-options");
const SHARED_SOURCES = join(REPO, "tools/obfuscated/sources");
const NUMBERS = join(REPO, "tools/js-confuser/sources/numbers.js");
const MODULE = join(HERE, "sources/module.js");
const BUNDLE = join(HERE, "sources/bundle.js");
const REGENERATOR = join(REPO, "fixtures/libraries/regenerator-runtime/rollup-cjs.js");

const SMALL = ["greeting", "functions", "objects", "classes", "control", "strings", "mixed", "numbers"];
const MEDIUM_PICK = ["control", "classes", "mixed", "strings"];
const HARD_PICK = ["control", "classes", "mixed"];
const LARGE = ["bundle", "regenerator"];
const PRESETS = ["minify", "light", "medium", "hard", "extreme"];
const MEDIUM_SEEDS = 3;
const TRANSFORMS = ["controlFlowFlatten", "opaquePredicate", "mixedBooleanArithmetic", "integerBytecode", "crossDependency", "scopeDeepen", "objectConstruction"];

const SOURCES = { numbers: NUMBERS, module: MODULE, bundle: BUNDLE, regenerator: REGENERATOR };
const sourceOf = (program) => SOURCES[program] ?? join(SHARED_SOURCES, `${program}.js`);
const sourceTypeOf = (program, settings) => (program === "module" || settings.sourceType === "module" ? "module" : "script");

const seedOf = (preset, program, n) => parseInt(sha256(`afterpack-options/${preset}/${program}/${n}`).slice(0, 8), 16) % 1_000_000_000;

const cell = (name, preset, settings, programs, seeds = 1) => ({ name, preset, settings, programs, seeds });

const off = (transform) => ({ [`transforms.${transform}.enabled`]: false });
const allOffBut = (...keep) => Object.assign({}, ...TRANSFORMS.filter((t) => !keep.includes(t)).map(off));
const COMPANION = "scopeDeepen";

function presetCells() {
  return PRESETS.map((preset) => {
    const programs = [...SMALL];
    if (["light", "medium", "hard"].includes(preset)) programs.push("module");
    if (["medium", "hard"].includes(preset)) programs.push(...LARGE);
    return cell(preset, preset, {}, programs, preset === "medium" ? MEDIUM_SEEDS : 1);
  });
}

function transformCells(preset, programs) {
  return TRANSFORMS.flatMap((t) => [cell(`${preset}-no-${t}`, preset, off(t), programs), cell(`${preset}-only-${t}`, preset, allOffBut(t), programs)]);
}

function pairCells(preset, programs) {
  return TRANSFORMS.filter((t) => t !== COMPANION).map((t) => cell(`${preset}-pair-${t}`, preset, allOffBut(t, COMPANION), programs));
}

function settingCells() {
  const m = MEDIUM_PICK;
  const h = HARD_PICK;
  return [
    ...transformCells("medium", m),
    ...pairCells("medium", m),
    cell("medium-strings-off", "medium", { "strings.encode": false }, m),
    cell("medium-strings-on", "medium", { "strings.encode": true }, m),
    cell("medium-strings-min8", "medium", { "strings.minLength": 8 }, m),
    cell("medium-strings-min24", "medium", { "strings.minLength": 24 }, m),
    cell("medium-rename-off", "medium", { "identifiers.rename": false }, m),
    cell("medium-globals-on", "medium", { "identifiers.globals.rename": true }, m),
    cell("medium-methods-off", "medium", { "identifiers.methods.rename": false }, m),
    cell("medium-inflation-12", "medium", { "inflation.max": 12 }, m),
    cell("medium-inflation-unlimited", "medium", { "inflation.max": "unlimited" }, m),
    cell("medium-complexity-3", "medium", { complexity: 3 }, m),
    cell("medium-complexity-10", "medium", { complexity: 10 }, m),
    cell("medium-complexity-30", "medium", { complexity: 30 }, m),
    cell("medium-script", "medium", { sourceType: "script" }, [...m, "module"]),
    cell("medium-module", "medium", { sourceType: "module" }, [...m, "module"]),
    ...transformCells("hard", h),
    cell("hard-strings-off", "hard", { "strings.encode": false }, h),
    cell("hard-rename-off", "hard", { "identifiers.rename": false }, h),
    cell("hard-globals-on", "hard", { "identifiers.globals.rename": true }, h),
    cell("hard-methods-off", "hard", { "identifiers.methods.rename": false }, h),
  ];
}

const flagsOf = (preset, seed, settings) => [`--preset=${preset}`, `--seed=${seed}`, ...Object.entries(settings).map(([k, v]) => `--${k}=${v}`)];

function writeBundle() {
  const parts = SMALL.map((program) => `;(() => {\n${readFileSync(sourceOf(program), "utf8").trimEnd()}\n})();\n`);
  writeFileSync(BUNDLE, parts.join(""));
}

function clean() {
  mkdirSync(join(OUT, "expected"), { recursive: true });
  for (const name of readdirSync(OUT)) {
    if (name.endsWith(".js")) rmSync(join(OUT, name));
  }
}

function expectedStdouts(programs, work) {
  const expected = {};
  for (const program of programs) {
    const ran = run(sourceOf(program), work);
    if (ran.status !== 0) throw new Error(`${program} does not run`);
    expected[program] = ran.stdout;
    const stem = relative(REPO, sourceOf(program)).split("/").pop().replace(/\.js$/, "");
    writeFileSync(join(OUT, "expected", `${stem}.stdout`), ran.stdout);
  }
  return expected;
}

function refusal(error) {
  const code = error.output.match(/DIAG_[A-Z_]+/)?.[0] ?? "no diagnostic code";
  return `exit ${error.status} ${code}`;
}

function build(state, job) {
  const { name, preset, settings, program, n } = job;
  const seed = seedOf(preset, program, n);
  const file = `${name}--${program}-${n}.js`;
  let code;
  try {
    code = obfuscate(sourceOf(program), flagsOf(preset, seed, settings), file, state.work, sourceTypeOf(program, settings));
  } catch (error) {
    if (!(error instanceof EngineRefusal)) throw error;
    state.notes.push(`# refused ${file}: ${refusal(error)}`);
    return;
  }
  const hash = sha256(code);
  if (state.seen.has(hash)) {
    state.notes.push(`# same-bytes ${file}: ${state.seen.get(hash)}`);
    return;
  }
  state.seen.set(hash, file);
  writeFileSync(join(OUT, file), code);
  state.bytes += Buffer.byteLength(code);
  const ran = run(join(OUT, file), state.work);
  const behaviour = ran.status === 0 && ran.stdout === state.expected[program] ? "node" : "residue-only:obfuscated-differs";
  const options = JSON.stringify({ preset, seed, ...settings });
  state.rows.push([file, name, relative(REPO, sourceOf(program)), seed, `${PACKAGE}@${state.version}`, behaviour, options, hash].join("\t"));
}

function jobsOf(cells) {
  return cells.flatMap((c) => c.programs.flatMap((program) => Array.from({ length: c.seeds }, (_, i) => ({ ...c, program, n: i + 1 }))));
}

function main() {
  writeBundle();
  clean();
  const cells = [...presetCells(), ...settingCells()];
  const programs = [...new Set(cells.flatMap((c) => c.programs))];
  const work = mkdtempSync(join(tmpdir(), "untwist-afterpack-options-"));
  const state = { work, version: engineVersion(), seen: new Map(), rows: [], notes: [], bytes: 0 };
  try {
    state.expected = expectedStdouts(programs, work);
    for (const job of jobsOf(cells)) build(state, job);
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  const header = [
    "# file\tcell\tsource\tseed\tobfuscator\tbehaviour\toptions\tsha256",
    `# generated by tools/afterpack/options.mjs with node ${process.version}: afterpack <file> --preset=<preset> --seed=<seed> --<setting>=<value> for every non-preset key in options, the local Free engine run in bubblewrap without network, no key and no Pro-only setting; a setting cell reuses its preset cell's seed for the same source; expected/<source>.stdout is node on the source; behaviour residue-only:obfuscated-differs means node on the obfuscated file does not print what the source prints`,
    `# refused rows are builds the engine refused (exit code and diagnostic); same-bytes rows are builds identical to the named fixture, so they are not kept; a pair cell keeps one transform and ${COMPANION}, because most transforms alone refuse with DIAG_TARGET_NOT_REACHED at any complexity`,
    ...state.notes,
  ];
  writeFileSync(join(OUT, "MANIFEST"), `${[...header, ...state.rows].join("\n")}\n`);
  process.stdout.write(`${cells.length} cells, ${state.rows.length} fixtures, ${state.notes.length} dropped, ${state.bytes} bytes\n`);
}

main();
