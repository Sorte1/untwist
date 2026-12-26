import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { threadId } from "node:worker_threads";

const KEY_PARTS = ["code", "source", "node", "host", "heapMb", "timeout", "hangTimeout", "slowCpu", "hangs", "silences", "tool"];

export function inputKey(parts) {
  const missing = KEY_PARTS.filter((name) => parts[name] === undefined);
  if (missing.length > 0) throw new Error(`the stored input key lacks ${missing.join(", ")}`);
  return createHash("sha256").update(JSON.stringify(KEY_PARTS.map((name) => parts[name]))).digest("hex");
}

function readEntry(file) {
  try {
    return JSON.parse(readFileSync(file, "utf8"));
  } catch {
    return undefined;
  }
}

function writeEntry(dir, file, value) {
  const draft = `${file}.${process.pid}-${threadId}`;
  mkdirSync(dir, { recursive: true });
  writeFileSync(draft, JSON.stringify(value));
  renameSync(draft, file);
}

export function storedInput(dir, parts, runInput) {
  if (!dir) return runInput();
  const file = join(dir, `${inputKey(parts)}.json`);
  const known = readEntry(file);
  if (known !== undefined) return known;
  const value = runInput();
  writeEntry(dir, file, value);
  return value;
}
