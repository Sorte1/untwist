export function exportTargets(value) {
  if (typeof value === "string") return [value];
  if (!value || typeof value !== "object") return [];
  return Object.values(value).flatMap(exportTargets);
}

export function scriptExport(value) {
  return exportTargets(value).some((target) => /\.(c|m)?js$/.test(target));
}

export function settledSource(found) {
  if (found.has(null)) return null;
  const packages = new Set([...found].map((source) => source.slice(0, source.lastIndexOf(":"))));
  if (packages.size !== 1) return null;
  return [...found].sort()[0];
}

export function creditedSources(found) {
  const sources = new Map();
  for (const [binding, source] of found) {
    if (!sources.has(binding)) sources.set(binding, new Set());
    sources.get(binding).add(source);
  }
  return Object.fromEntries([...sources].map(([binding, owners]) => [binding, settledSource(owners)]).filter(([, value]) => value));
}
