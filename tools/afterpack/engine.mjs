import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

export const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO = resolve(HERE, "../..");
const RUNNER = join(REPO, "tools/unpack-run.mjs");
const require = createRequire(join(HERE, "package.json"));
export const PACKAGE = "afterpack";
const CLI = require.resolve(`${PACKAGE}/dist/cli.js`);
const acorn = require("acorn");
const SLOT = process.env.UNTWIST_RUN_SLOT ?? "untwist-run-slot";
const INPUT = "src/input.js";

export const sha256 = (text) => createHash("sha256").update(text).digest("hex");

export const engineVersion = () => JSON.parse(readFileSync(require.resolve(`${PACKAGE}/package.json`), "utf8")).version;

export class EngineRefusal extends Error {
  constructor(name, status, output) {
    super(`${name}: exit ${status}: ${output}`);
    this.status = status;
    this.output = output;
  }
}

function sandbox(work, command) {
  const args = ["--ro-bind", "/", "/", "--bind", work, work, "--tmpfs", "/tmp", "--unshare-net", "--unshare-pid", "--die-with-parent", "--chdir", work];
  return ["bwrap", [...args, ...command]];
}

function parses(code, sourceType) {
  acorn.parse(code, { ecmaVersion: "latest", sourceType });
}

export function obfuscate(source, flags, name, root, sourceType = "script") {
  const work = mkdtempSync(join(root, "run-"));
  try {
    mkdirSync(join(work, "src"));
    copyFileSync(source, join(work, INPUT));
    const [command, args] = sandbox(work, [process.execPath, CLI, INPUT, ...flags]);
    const result = spawnSync(command, args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024, env: { PATH: process.env.PATH, HOME: work } });
    if (result.status !== 0) throw new EngineRefusal(name, result.status, `${result.stderr}${result.stdout}`);
    const out = readFileSync(join(work, INPUT), "utf8");
    if (out.includes(REPO) || out.includes(HERE) || out.includes(work)) throw new Error(`${name} embeds a local path`);
    parses(out, sourceType);
    return out.endsWith("\n") ? out : `${out}\n`;
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

export function run(file, cwd) {
  const result = spawnSync(SLOT, ["timeout", "30", process.execPath, "--no-warnings", RUNNER, "--loader", "node", file], {
    cwd,
    encoding: "utf8",
    maxBuffer: 64 * 1024 * 1024,
  });
  return { status: result.status, stdout: result.stdout };
}
