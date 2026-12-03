import assert from "node:assert/strict";
import { test } from "node:test";
import { browserSubstitution } from "../browser.mjs";

test("a package without browser rules runs as bundled", () => {
  assert.equal(browserSubstitution({ main: "index.js", exports: { ".": { require: "./index.js", default: "./index.mjs" } } }), null);
});

test("a browser field equal to main runs as bundled", () => {
  assert.equal(browserSubstitution({ main: "./lib/index.js", browser: "lib/index" }), null);
});

test("a browser field that differs from main is substituted", () => {
  assert.match(browserSubstitution({ main: "index.js", browser: "browser.js" }), /browser field "browser.js" differs from main/);
});

test("a browser field map is substituted", () => {
  assert.match(browserSubstitution({ browser: { "./node.js": "./browser.js" } }), /browser field is a map/);
});

test("an imports map with a browser condition is substituted", () => {
  const data = { main: "index.js", imports: { "#platform": { browser: "./platform-browser.js", default: "./platform-node.js" } } };
  assert.match(browserSubstitution(data), /imports map has a browser condition/);
});

test("an exports map with a nested browser condition is substituted", () => {
  const data = { exports: { ".": { import: { browser: "./web.mjs", default: "./node.mjs" }, require: "./node.cjs" } } };
  assert.match(browserSubstitution(data), /exports map has a browser condition/);
});

test("a browser condition inside a fallback array is substituted", () => {
  assert.match(browserSubstitution({ exports: [{ browser: "./web.js" }, "./index.js"] }), /exports map has a browser condition/);
});

test("a browser field equal to main does not hide an imports browser condition", () => {
  const data = { main: "index.js", browser: "index.js", imports: { "#io": { browser: "./io-web.js", node: "./io.js" } } };
  assert.match(browserSubstitution(data), /imports map has a browser condition/);
});

test("a subpath named browser is not a condition", () => {
  assert.equal(browserSubstitution({ exports: { "./browser": "./browser.js", ".": "./index.js" } }), null);
});
