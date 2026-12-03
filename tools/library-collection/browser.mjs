import { join } from "node:path";

const CONDITION_MAPS = ["exports", "imports"];

function sameEntry(left, right) {
  const normal = (path) => join("/", path).replace(/\.js$/, "");
  return normal(left) === normal(right);
}

function browserField(data) {
  const browser = data.browser;
  const main = data.main ?? "index.js";
  if (browser === undefined) return null;
  if (typeof browser === "string" && typeof main === "string" && sameEntry(browser, main)) return null;
  if (typeof browser === "string") return `its package.json browser field ${JSON.stringify(browser)} differs from main`;
  return "its package.json browser field is a map the bundler applies and node does not";
}

function hasBrowserCondition(map) {
  if (map === null || typeof map !== "object") return false;
  if (Array.isArray(map)) return map.some(hasBrowserCondition);
  return Object.entries(map).some(([key, value]) => key === "browser" || hasBrowserCondition(value));
}

export function browserSubstitution(data) {
  const field = browserField(data);
  if (field) return field;
  const map = CONDITION_MAPS.find((name) => hasBrowserCondition(data[name]));
  return map ? `its package.json ${map} map has a browser condition the bundler applies and node does not` : null;
}
