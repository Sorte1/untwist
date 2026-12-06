import assert from "node:assert/strict";
import { test } from "node:test";
import { creditedSources, scriptExport, settledSource } from "../sources.mjs";

test("a subpath that only exports types is not a script", () => {
  assert.equal(scriptExport("./jsx.d.ts"), false);
  assert.equal(scriptExport({ types: "./x.d.mts", default: "./x.css" }), false);
});

test("a subpath with a script under any condition is a script", () => {
  assert.equal(scriptExport({ types: "./a.d.ts", import: "./a.mjs", require: "./a.cjs" }), true);
  assert.equal(scriptExport({ import: { browser: "./b.js" } }), true);
});

test("a name declared in two files of one package keeps the first file", () => {
  const found = new Set(["npm:react-dom@19.2.0:cjs/react-dom-profiling.profiling.js", "npm:react-dom@19.2.0:cjs/react-dom-client.production.js"]);
  assert.equal(settledSource(found), "npm:react-dom@19.2.0:cjs/react-dom-client.production.js");
});

test("a name declared in two packages or outside the packages is dropped", () => {
  assert.equal(settledSource(new Set(["npm:a@1.0.0:index.js", "npm:b@1.0.0:index.js"])), null);
  assert.equal(settledSource(new Set(["npm:a@1.0.0:index.js", "npm:a@2.0.0:index.js"])), null);
  assert.equal(settledSource(new Set(["npm:a@1.0.0:index.js", null])), null);
});

test("a name declared in one file keeps it", () => {
  assert.equal(settledSource(new Set(["npm:a@1.0.0:lib/x.js"])), "npm:a@1.0.0:lib/x.js");
});

test("a name declared in one package and written as a method of another is dropped", () => {
  const found = [
    ["D", "npm:react-dom@18.3.1:cjs/react-dom.production.min.js"],
    ["D", "npm:date-fns@2.30.0:esm/_lib/format/formatters/index.js"],
    ["format", "npm:date-fns@2.30.0:esm/format/index.js"],
  ];
  assert.deepEqual(creditedSources(found), { format: "npm:date-fns@2.30.0:esm/format/index.js" });
});
