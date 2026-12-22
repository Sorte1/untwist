import { spawn, spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const HELPER = fileURLToPath(import.meta.url);
const MAX_STDOUT = 4 * 1024 * 1024;
const MAX_STDERR = 4000;
const HELPER_MARGIN_SECONDS = 30;
const TICKS_PER_SECOND = 100;

function isUnfinished(result, wanted, neverExits) {
  if (!result.timedOut || !wanted.startsWith(result.stdout)) return false;
  return !neverExits || result.stdout !== wanted;
}

export function runUntilSettled(run, runSlow, wanted, neverExits) {
  const first = run();
  return isUnfinished(first, wanted, neverExits) ? { ...runSlow(), slow: true } : { ...first, slow: false };
}

function cpuSecondsOf(pid) {
  try {
    const fields = readFileSync(`/proc/${pid}/stat`, "utf8").split(") ").pop().split(" ");
    return (Number(fields[11]) + Number(fields[12])) / TICKS_PER_SECOND;
  } catch {
    return undefined;
  }
}

function watch({ command, args, cwd, wanted, neverExits, cpuSeconds, graceSeconds, wallSeconds }) {
  return new Promise((done) => {
    const started = performance.now();
    const child = spawn("prlimit", ["--core=0", `--cpu=${cpuSeconds}`, command, ...args], { cwd, stdio: ["ignore", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    let stopped = false;
    let grace;
    let printedAt;
    const stop = () => {
      stopped = true;
      child.kill("SIGKILL");
    };
    const wall = setTimeout(stop, wallSeconds * 1000);
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stderr.on("data", (text) => (stderr = (stderr + text).slice(0, MAX_STDERR)));
    child.stdout.on("data", (text) => {
      stdout = (stdout + text).slice(0, MAX_STDOUT);
      if (!wanted.startsWith(stdout)) return stop();
      if (stdout !== wanted) return;
      printedAt = cpuSecondsOf(child.pid);
      if (neverExits) grace = setTimeout(stop, graceSeconds * 1000);
    });
    child.on("error", (error) => {
      stderr = String(error.message);
    });
    child.on("close", (status, signal) => {
      clearTimeout(wall);
      clearTimeout(grace);
      const timedOut = stopped || signal === "SIGXCPU" || signal === "SIGKILL";
      done({ stdout, stderr, status, timedOut, printedAt, ms: performance.now() - started });
    });
  });
}

export function isTooSlow(result, wanted, neverExits) {
  return result.slow && isUnfinished(result, wanted, neverExits);
}

export function runWithCpuBudget(job) {
  const result = spawnSync(process.execPath, [HELPER], { input: JSON.stringify(job), encoding: "utf8", maxBuffer: 4 * MAX_STDOUT, timeout: (job.wallSeconds + HELPER_MARGIN_SECONDS) * 1000, killSignal: "SIGKILL" });
  if (result.status !== 0) throw new Error(`the CPU-budget run failed: ${result.error?.message ?? result.stderr.slice(0, 300)}`);
  return JSON.parse(result.stdout);
}

if (process.argv[1] === HELPER) {
  process.stdout.write(JSON.stringify(await watch(JSON.parse(readFileSync(0, "utf8")))));
}
