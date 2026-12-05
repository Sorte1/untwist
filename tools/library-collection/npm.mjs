import { bundleable } from "./policy.mjs";

const BULK = 128;
const DOWNLOADS = "https://api.npmjs.org/downloads/point/last-month/";
const VERSIONS = "https://api.npmjs.org/versions/";
const REGISTRY = "https://registry.npmjs.org/";
const PARALLEL = 6;
const API_PAUSE = 250;
const API_TRIES = 60;
const API_BACKOFF = 30000;
const REGISTRY_TRIES = 6;
const CHECKPOINT = 50;
const DAYS_PER_MONTH = 30;
const DAYS_PER_WEEK = 7;
const MANIFEST_FIELDS = ["name", "version", "deprecated", "main", "module", "browser", "exports", "bin", "types", "typings", "files", "gypfile", "os", "cpu", "engines", "dependencies"];

const pause = (ms) => new Promise((done) => setTimeout(done, ms));

async function fetchJson(url, tries, backoff) {
  for (let attempt = 0; attempt < tries; attempt++) {
    const response = await fetch(url, { headers: { "user-agent": "untwist-library-collection" } }).catch(() => null);
    if (response?.status === 404) return null;
    if (response?.ok) return response.json();
    const after = Number(response?.headers.get("retry-after"));
    const wait = after > 0 ? after * 1000 : backoff(attempt);
    console.error(`${url.slice(0, 120)}: ${response?.status ?? "no connection"}, again in ${wait / 1000} s`);
    await pause(wait);
  }
  console.error(`${url}: no answer, skipped`);
  return null;
}

const registryJson = (url) => fetchJson(url, REGISTRY_TRIES, (attempt) => 5000 * (attempt + 1));

let apiTurn = Promise.resolve();
function apiJson(url) {
  const turn = apiTurn.then(() => fetchJson(url, API_TRIES, () => API_BACKOFF));
  apiTurn = turn.then(() => pause(API_PAUSE));
  return turn;
}

async function parallel(items, work) {
  let next = 0;
  const worker = async () => {
    while (next < items.length) await work(items[next++]);
  };
  await Promise.all(Array.from({ length: PARALLEL }, worker));
}

async function sequence(items, work, save, what) {
  for (const [index, item] of items.entries()) {
    await work(item);
    if ((index + 1) % CHECKPOINT === 0) {
      save();
      console.error(`${what}: ${index + 1} of ${items.length}`);
    }
  }
  save();
}

async function plainCounts(data, names) {
  const plain = names.filter((name) => !name.startsWith("@"));
  for (let at = 0; at < plain.length; at += BULK) {
    const chunk = plain.slice(at, at + BULK);
    const counts = await apiJson(DOWNLOADS + chunk.join(","));
    if (counts === null) continue;
    for (const name of chunk) {
      const count = chunk.length === 1 ? counts.downloads : counts[name]?.downloads;
      if (count > 0) data.packages[name] = { downloads: count };
      else data.missing.push(name);
    }
  }
}

const trimmed = (manifest) =>
  Object.fromEntries(MANIFEST_FIELDS.filter((field) => manifest[field] !== undefined).map((field) => [field, manifest[field]]));

async function manifests(data, names) {
  const wanted = names.filter((name) => data.packages[name] && data.packages[name].manifest === undefined);
  await parallel(wanted, async (name) => {
    const manifest = await registryJson(`${REGISTRY}${name.replace("/", "%2f")}/latest`);
    if (manifest === null) {
      delete data.packages[name];
      data.missing.push(name);
      return;
    }
    data.packages[name].manifest = trimmed(manifest);
    data.packages[name].latest = manifest.version ?? null;
  });
}

async function perVersion(data, name) {
  const found = await apiJson(`${VERSIONS}${encodeURIComponent(name)}/last-week`);
  const versions = found?.downloads ?? {};
  data.packages[name].versions = versions;
  if (data.packages[name].downloads === null) {
    const weekly = Object.values(versions).reduce((sum, count) => sum + count, 0);
    data.packages[name].downloads = Math.round((weekly * DAYS_PER_MONTH) / DAYS_PER_WEEK);
  }
}

export async function downloadCounts(names) {
  const counts = {};
  const plain = names.filter((name) => !name.startsWith("@"));
  for (let at = 0; at < plain.length; at += BULK) {
    const chunk = plain.slice(at, at + BULK);
    const found = await apiJson(DOWNLOADS + chunk.join(","));
    for (const name of chunk) counts[name] = (chunk.length === 1 ? found?.downloads : found?.[name]?.downloads) ?? 0;
  }
  for (const name of names.filter((name) => name.startsWith("@"))) {
    counts[name] = (await apiJson(DOWNLOADS + name))?.downloads ?? 0;
  }
  return counts;
}

export function eligible(data, names, curated, skip) {
  return names
    .filter((name) => data.packages[name]?.latest && !skip.has(name))
    .filter((name) => bundleable(data.packages[name].manifest, curated.has(name)))
    .filter((name) => data.packages[name].downloads > 0)
    .sort((a, b) => data.packages[b].downloads - data.packages[a].downloads || a.localeCompare(b));
}

export async function fillSnapshot(data, names, { curated, skip, top, always, save }) {
  const fresh = names.filter((name) => !(name in data.packages) && !data.missing.includes(name));
  await plainCounts(data, fresh);
  for (const name of fresh.filter((name) => name.startsWith("@"))) data.packages[name] = { downloads: null };
  await manifests(data, names);
  save();
  const unknown = names.filter(
    (name) => data.packages[name]?.downloads === null && data.packages[name].latest && !skip.has(name) && bundleable(data.packages[name].manifest, curated.has(name)),
  );
  await sequence(unknown, (name) => perVersion(data, name), save, "scoped downloads");
  const chosen = [...new Set([...eligible(data, names, curated, skip).slice(0, top), ...always.filter((name) => data.packages[name]?.latest)])];
  await sequence(chosen.filter((name) => data.packages[name].versions === undefined), (name) => perVersion(data, name), save, "per-version downloads");
}
