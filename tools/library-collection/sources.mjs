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
