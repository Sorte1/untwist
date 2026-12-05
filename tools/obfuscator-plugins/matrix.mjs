import { createHash } from "node:crypto";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = resolve(HERE, "../..");
const OUT = join(REPO, "fixtures/obfuscator-plugins");
const SOURCES = join(REPO, "tools/obfuscated/sources");
const require = createRequire(join(HERE, "package.json"));
const SEED = 7;
const PROGRAMS = ["empty-log", "greeting", "functions", "objects", "classes", "control", "strings", "mixed", "test"];

const STRINGS = {
  stringArray: true,
  stringArrayEncoding: ["rc4"],
  stringArrayRotate: true,
  stringArrayShuffle: true,
  stringArrayWrappersCount: 2,
  stringArrayWrappersType: "function",
  stringArrayThreshold: 1,
  splitStrings: true,
  splitStringsChunkLength: 4,
};
const HEAVY = {
  ...STRINGS,
  controlFlowFlattening: true,
  controlFlowFlatteningThreshold: 1,
  deadCodeInjection: true,
  deadCodeInjectionThreshold: 0.5,
  transformObjectKeys: true,
  numbersToExpressions: true,
  simplify: true,
};
const SELF_DEFENDING = { ...STRINGS, selfDefending: true, disableConsoleOutput: false };

const CELLS = {
  "webpack-prod-default": { plugin: "webpack-obfuscator", build: webpackBuild, mode: "production", options: {} },
  "webpack-prod-strings": { plugin: "webpack-obfuscator", build: webpackBuild, mode: "production", options: STRINGS },
  "webpack-dev-strings": { plugin: "webpack-obfuscator", build: webpackBuild, mode: "development", options: STRINGS },
  "webpack-prod-heavy": { plugin: "webpack-obfuscator", build: webpackBuild, mode: "production", options: HEAVY },
  "webpack-prod-self-defending": { plugin: "webpack-obfuscator", build: webpackBuild, mode: "production", options: SELF_DEFENDING },
  "rollup-per-module-strings": { plugin: "rollup-plugin-obfuscator", build: rollupBuild, global: false, options: STRINGS },
  "rollup-global-strings": { plugin: "rollup-plugin-obfuscator", build: rollupBuild, global: true, options: STRINGS },
  "rollup-global-heavy": { plugin: "rollup-plugin-obfuscator", build: rollupBuild, global: true, options: HEAVY },
  "vite-strings": { plugin: "vite-plugin-javascript-obfuscator", build: viteBuild, options: STRINGS },
  "vite-heavy": { plugin: "vite-plugin-javascript-obfuscator", build: viteBuild, options: HEAVY },
  "gulp-strings": { plugin: "gulp-javascript-obfuscator", build: gulpBuild, options: STRINGS },
  "gulp-heavy": { plugin: "gulp-javascript-obfuscator", build: gulpBuild, options: HEAVY },
};

const sha256 = (text) => createHash("sha256").update(text).digest("hex");
const sourceOf = (program) => join(SOURCES, `${program}.js`);
const version = (name) => require(`${name}/package.json`).version;
const nestedVersion = (parent, name) => createRequire(require.resolve(`${parent}/package.json`))(`${name}/package.json`).version;
const obfuscatorOptions = (cell) => ({ ...cell.options, seed: SEED });

function project(program) {
  const dir = mkdtempSync(join(tmpdir(), "untwist-plugins-"));
  writeFileSync(join(dir, "prog.js"), readFileSync(sourceOf(program), "utf8"));
  writeFileSync(join(dir, "helper.js"), "exports.ready = function ready(n) { return n + 1; };\n");
  writeFileSync(join(dir, "entry.js"), 'const helper = require("./helper.js");\nhelper.ready(1);\nrequire("./prog.js");\n');
  writeFileSync(join(dir, "entry.mjs"), 'import "./prog.js";\n');
  return dir;
}

function webpackBuild(cell, dir) {
  const webpack = require("webpack");
  const WebpackObfuscator = require("webpack-obfuscator");
  const config = {
    mode: cell.mode,
    devtool: false,
    target: "node",
    context: dir,
    entry: "./entry.js",
    output: { path: join(dir, "out"), filename: "main.js" },
    plugins: [new WebpackObfuscator(obfuscatorOptions(cell), [])],
  };
  return new Promise((done, fail) =>
    webpack(config, (error, stats) => {
      if (error || stats.hasErrors()) return fail(error ?? new Error(stats.toString("errors-only")));
      done(readFileSync(join(dir, "out/main.js"), "utf8"));
    }),
  );
}

async function rollupBuild(cell, dir) {
  const { rollup } = await import(pathToFileURL(require.resolve("rollup")).href);
  const module = await import(pathToFileURL(require.resolve("rollup-plugin-obfuscator")).href);
  const factory = module.default?.default ?? module.default ?? module.obfuscator;
  const plugin = factory({ global: cell.global, options: obfuscatorOptions(cell) });
  const bundle = await rollup({ input: join(dir, "entry.mjs"), plugins: [plugin], onwarn: () => {} });
  const { output } = await bundle.generate({ format: "cjs" });
  return output[0].code;
}

async function viteBuild(cell, dir) {
  const vite = await import(pathToFileURL(require.resolve("vite")).href);
  const module = await import(pathToFileURL(require.resolve("vite-plugin-javascript-obfuscator")).href);
  const factory = module.default?.default ?? module.default;
  await vite.build({
    root: dir,
    logLevel: "silent",
    configFile: false,
    plugins: [factory({ apply: "build", options: obfuscatorOptions(cell) })],
    build: {
      ssr: join(dir, "entry.mjs"),
      outDir: join(dir, "out"),
      minify: false,
      rollupOptions: { output: { format: "cjs", entryFileNames: "main.cjs" } },
    },
  });
  return readFileSync(join(dir, "out/main.cjs"), "utf8");
}

function gulpBuild(cell, dir) {
  const plugin = require("gulp-javascript-obfuscator");
  const Vinyl = require("vinyl");
  const contents = readFileSync(join(dir, "prog.js"));
  return new Promise((done, fail) => {
    const stream = plugin(obfuscatorOptions(cell));
    stream.on("data", (file) => done(file.contents.toString()));
    stream.on("error", fail);
    stream.write(new Vinyl({ path: "/src/prog.js", base: "/src", contents }));
    stream.end();
  });
}

async function buildCase(cellName, program, file) {
  const cell = CELLS[cellName];
  const dir = project(program);
  try {
    const code = await cell.build(cell, dir);
    const text = code.endsWith("\n") ? code : `${code}\n`;
    if (text.includes(dir) || text.includes(REPO) || text.includes(HERE)) throw new Error(`${cellName}/${program} embeds a local path`);
    writeFileSync(file, text);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function obfuscatorOf(cell) {
  if (cell.plugin === "vite-plugin-javascript-obfuscator") return nestedVersion(cell.plugin, "javascript-obfuscator");
  return version("javascript-obfuscator");
}

function toolOf(cell) {
  const bundler = { "webpack-obfuscator": "webpack", "rollup-plugin-obfuscator": "rollup", "vite-plugin-javascript-obfuscator": "vite" }[cell.plugin];
  const host = bundler ? ` ${bundler}@${version(bundler)}` : "";
  return `${cell.plugin}@${version(cell.plugin)}${host} javascript-obfuscator@${obfuscatorOf(cell)}`;
}

function optionsOf(cell) {
  const host = cell.mode ? { mode: cell.mode } : cell.global === undefined ? {} : { global: cell.global };
  return JSON.stringify({ ...host, obfuscator: obfuscatorOptions(cell) });
}

function runNode(file, cwd) {
  const result = spawnSync("timeout", ["30", process.execPath, file], { cwd, encoding: "utf8", maxBuffer: 64 * 1024 * 1024 });
  return { status: result.status, stdout: result.stdout };
}

function generate(cellName, program, file) {
  execFileSync(process.execPath, [fileURLToPath(import.meta.url), "--case", cellName, program, file], { stdio: "inherit" });
}

function clean() {
  mkdirSync(join(OUT, "expected"), { recursive: true });
  for (const name of readdirSync(OUT)) {
    if (name.endsWith(".js")) rmSync(join(OUT, name));
  }
}

function expectedStdouts(work) {
  const expected = {};
  for (const program of PROGRAMS) {
    const ran = runNode(sourceOf(program), work);
    if (ran.status !== 0) throw new Error(`${program} does not run`);
    expected[program] = ran.stdout;
    writeFileSync(join(OUT, "expected", `${program}.stdout`), ran.stdout);
  }
  return expected;
}

function row(cellName, program, expected, work) {
  const cell = CELLS[cellName];
  const name = `${cellName}--${program}-1.js`;
  const file = join(OUT, name);
  generate(cellName, program, file);
  const code = readFileSync(file, "utf8");
  const ran = runNode(file, work);
  const behaviour = ran.status === 0 && ran.stdout === expected[program] ? "node" : "residue-only:obfuscated-differs";
  return [name, cellName, relative(REPO, sourceOf(program)), SEED, toolOf(cell), behaviour, optionsOf(cell), sha256(code)].join("\t");
}

function main() {
  clean();
  const work = mkdtempSync(join(tmpdir(), "untwist-plugins-run-"));
  const manifest = [
    "# file\tcell\tsource\tseed\tobfuscator\tbehaviour\toptions\tsha256",
    `# generated by tools/obfuscator-plugins/matrix.mjs with node ${process.version}; each case is built in a fresh node process; webpack bundles entry.js (helper.js + the source), rollup and vite bundle entry.mjs (the source) as cjs, gulp obfuscates the source alone; expected/<source>.stdout is node on the source; behaviour residue-only:obfuscated-differs means node on the bundle does not print what the source prints`,
  ];
  try {
    const expected = expectedStdouts(work);
    for (const cellName of Object.keys(CELLS)) {
      for (const program of PROGRAMS) manifest.push(row(cellName, program, expected, work));
      process.stdout.write(`${cellName}\n`);
    }
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
  writeFileSync(join(OUT, "MANIFEST"), `${manifest.join("\n")}\n`);
  process.stdout.write(`${Object.keys(CELLS).length} cells, ${manifest.length - 2} fixtures in ${relative(REPO, OUT)}\n`);
}

if (process.argv[2] === "--case") await buildCase(process.argv[3], process.argv[4], process.argv[5]);
else main();
