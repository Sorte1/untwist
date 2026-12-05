import assert from "node:assert/strict";
import { test } from "node:test";
import { tableLabels } from "../labels.mjs";
import { eligible } from "../npm.mjs";
import { browserReady, bundleable, nodeOnly, pickVersions, toolingName } from "../policy.mjs";

const limits = { major: 4, minor: 8 };

test("type packages and build tooling are not candidates", () => {
  for (const name of ["@types/react", "@babel/core", "eslint-plugin-react", "css-loader", "postcss-nested", "@vitejs/plugin-react", "jest-util", "create-react-cli", "react-native-svg", "expo-modules-core"]) {
    assert.equal(toolingName(name), true, name);
  }
  for (const name of ["react", "three", "@vue/runtime-core", "globalthis", "node-forge", "lodash-es"]) {
    assert.equal(toolingName(name), false, name);
  }
});

test("a browser field, a module field or a browser or module export condition marks a browser package", () => {
  assert.equal(browserReady({ browser: "dist/web.js" }), true);
  assert.equal(browserReady({ browser: { fs: false } }), true);
  assert.equal(browserReady({ module: "index.mjs" }), true);
  assert.equal(browserReady({ exports: { ".": { browser: "./web.js", default: "./node.js" } } }), true);
  assert.equal(browserReady({ exports: { ".": { module: "./index.mjs", require: "./index.cjs" } } }), true);
  assert.equal(browserReady({ main: "index.js", exports: { ".": { require: "./index.cjs", import: "./index.mjs" } } }), false);
});

test("native addons and packages built on node-only dependencies are node only", () => {
  assert.equal(nodeOnly({ gypfile: true }), true);
  assert.equal(nodeOnly({ os: ["darwin"] }), true);
  assert.equal(nodeOnly({ dependencies: { ws: "^8.0.0" } }), true);
  assert.equal(nodeOnly({ browser: { ws: false }, dependencies: { ws: "^8.0.0" } }), false);
  assert.equal(nodeOnly({ dependencies: { "object-assign": "^4.0.0" } }), false);
});

test("found packages need a browser signal while curated ones keep the old rule", () => {
  const plain = { name: "left-pad", version: "1.3.0", main: "index.js" };
  assert.equal(bundleable(plain, true), true);
  assert.equal(bundleable(plain, false), false);
  assert.equal(bundleable({ ...plain, module: "index.mjs" }, false), true);
  assert.equal(bundleable({ ...plain, module: "index.mjs", bin: { pad: "cli.js" } }, false), false);
  assert.equal(bundleable({ ...plain, module: "index.mjs", deprecated: "use String#padStart" }, false), false);
  assert.equal(bundleable({ name: "@types/node", version: "1.0.0", main: "" }, true), false);
});

test("a type-only package has no code to fingerprint", () => {
  assert.equal(bundleable({ name: "csstype", version: "3.1.3", types: "index.d.ts", module: "" }, false), false);
});

const info = {
  latest: "3.2.1",
  versions: { "1.0.0": 10, "1.4.2": 300, "2.0.0": 50, "2.3.0": 900, "2.3.1": 2000, "3.0.0": 400, "3.2.0": 1000, "3.2.1": 6000, "3.3.0-beta.1": 5000 },
};

test("a package outside the top 100 takes the latest patch of every major with downloads", () => {
  assert.deepEqual(pickVersions(info, 150, limits), ["1.4.2", "2.3.1", "3.2.0", "3.2.1"]);
});

test("a top 100 package takes the latest patch of every minor with downloads", () => {
  assert.deepEqual(pickVersions(info, 5, limits), ["1.4.2", "2.3.1", "3.0.0", "3.2.0", "3.2.1"]);
});

test("per-version downloads are covered up to 80% before groups are added", () => {
  assert.deepEqual(pickVersions(info, 150, { major: 2, minor: 2 }), ["2.3.1", "3.2.1"]);
});

test("a group under 2% of the downloads is not taken", () => {
  const skewed = { latest: "2.0.0", versions: { "1.0.0": 1, "2.0.0": 1000 } };
  assert.deepEqual(pickVersions(skewed, 150, limits), ["2.0.0"]);
});

test("fixed versions win over the policy", () => {
  assert.deepEqual(pickVersions(info, 0, limits, ["0.2.0", "0.10.0"]), ["0.2.0", "0.10.0"]);
});

test("candidates rank by downloads and drop skipped, unknown and non-browser packages", () => {
  const browser = (name) => ({ name, version: "1.0.0", module: "index.mjs" });
  const data = {
    packages: {
      a: { downloads: 10, latest: "1.0.0", manifest: browser("a") },
      b: { downloads: 30, latest: "1.0.0", manifest: browser("b") },
      "@s/c": { downloads: null, latest: "1.0.0", manifest: browser("@s/c") },
      d: { downloads: 50, latest: "1.0.0", manifest: { name: "d", version: "1.0.0", main: "index.js" } },
      e: { downloads: 40, latest: "1.0.0", manifest: browser("e") },
    },
  };
  assert.deepEqual(eligible(data, ["a", "b", "@s/c", "d", "e", "f"], new Set(), new Set(["e"])), ["b", "a"]);
  assert.deepEqual(eligible(data, ["a", "d"], new Set(["d"]), new Set()), ["d", "a"]);
});

test("table labels are read from the rows, order rows aside", () => {
  const text = ["#untwist-library-table\tv2\tvue", "#strings\t4", "-", "vue", "@vue/shared", "hidden", "#lists\t1", "0", "#rows\t3", "1\t2\t1\t0\t0\tf\t0\t0\t0\t3", "1\t3\t2\t0\t0\tm\t0\t0\t0\t3", "1\t4\t3\t0\t0\to\t0\t0\t0\t3"].join("\n");
  assert.deepEqual([...tableLabels(text)], ["vue", "@vue/shared"]);
});
