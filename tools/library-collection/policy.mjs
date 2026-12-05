import { ascending, compareVersions, isRelease } from "./common.mjs";

export const COVERAGE = 0.8;
export const MINOR_RANK = 100;
export const GROUP_SHARE = 0.02;

const TOOLING_SCOPES = new Set([
  "@types", "@babel", "@typescript-eslint", "@eslint", "@eslint-community", "@jest", "@vitest", "@storybook", "@rollup",
  "@vitejs", "@esbuild", "@swc", "@parcel", "@lerna", "@nx", "@nrwl", "@pnpm", "@npmcli", "@cspell", "@csstools",
  "@commitlint", "@semantic-release", "@changesets", "@napi-rs", "@oxc-parser", "@oxc-transform", "@oxc-resolver",
  "@oxlint", "@rolldown", "@rspack", "@unrs", "@img", "@webassemblyjs", "@webpack-cli", "@nestjs", "@fastify",
  "@oclif", "@aws-cdk", "@pulumi", "@google-cloud", "@grpc", "@prisma", "@wdio", "@percy", "@applitools", "@cucumber",
  "@secretlint", "@rushstack", "@microsoft", "@electron-forge", "@electron", "@verdaccio", "@netlify", "@vercel",
  "@nuxt", "@docusaurus", "@graphql-codegen", "@graphql-inspector", "@svgr", "@tsconfig", "@smithy", "@aws-sdk",
  "@aws-crypto", "@salesforce", "@nomicfoundation", "@inquirer", "@hapi", "@playwright", "@puppeteer", "@sigstore",
  "@tufjs", "@octokit", "@angular-devkit", "@schematics", "@sentry-internal", "@stylistic", "@trivago",
  "@ianvs", "@biomejs", "@tailwindcss", "@unocss", "@astrojs", "@remix-run", "@next", "@expo", "@react-native",
  "@react-native-community", "@capacitor", "@ionic", "@cloudflare", "@workflow", "@scalar", "@backstage", "@vscode",
  "@langchain", "@stoplight", "@module-federation", "@datadog", "@opentelemetry", "@azure", "@firebase", "@stdlib",
]);

const TOOLING_NAMES = [
  /^eslint/, /(^|-)eslint-(plugin|config)/, /^babel-(plugin|preset|loader|jest|core|register|runtime|cli)/,
  /-loader$/, /^webpack/, /-webpack-plugin$/, /^rollup/, /^vite($|-)/, /^vitest/, /^jest/, /-jest$/, /^karma/, /^mocha/,
  /^postcss-/, /^stylelint/, /^prettier/, /^typescript/, /^ts-/, /^tsx$/, /^tslint/, /^grunt/, /^gulp/, /^husky$/,
  /^lint-staged$/, /^semantic-release/, /-cli$/, /^cli-/, /^nodemon/,
  /^npm-/, /^yarn/, /^pnpm/, /^lerna/, /^nx$/, /^esbuild/, /^@?esbuild-/, /^terser/, /^uglify/, /^sass$/, /^less$/,
  /^stylus/, /^nyc$/, /^c8$/, /^istanbul/, /^puppeteer/, /^playwright/, /^selenium/, /^cypress/, /^electron/,
  /^express/, /^koa/, /^fastify/, /^hapi/, /^next$/, /^nuxt/, /^gatsby/, /^storybook/, /^chromedriver/, /^sharp$/,
  /^fsevents$/, /^chokidar$/, /^glob$/, /^glob-/, /^globby$/, /^fs-/, /-fs$/, /^graceful-fs$/, /^mkdirp/, /^rimraf/, /^tar(-|$)/,
  /^dotenv/, /^cross-env$/, /^concurrently$/, /^serve(-|$)/, /^http-proxy/, /^proxy-agent/, /-agent$/,
  /^mysql/, /^pg(-|$)/, /^sqlite/, /^mongo/, /^redis/, /^ioredis/, /^knex$/, /^sequelize/, /^typeorm/, /^aws-/,
  /^react-native/, /^expo(-|$)/, /^@?swc/, /^lightningcss/, /^browserslist/, /^caniuse/, /^core-js/, /^@?types-/,
];

const NODE_ONLY_DEPENDENCIES = new Set([
  "ws", "fs-extra", "graceful-fs", "chokidar", "node-gyp", "node-gyp-build", "bindings", "node-addon-api",
  "prebuild-install", "nan", "fsevents", "cross-spawn", "execa", "child-process-promise", "tar", "mkdirp", "rimraf",
  "glob", "fast-glob", "globby", "find-up", "pkg-dir", "resolve-from", "import-local", "commander", "yargs",
  "meow", "cac", "inquirer", "ora", "express", "koa", "fastify", "@napi-rs/cli",
]);

export function toolingName(name) {
  if (name.startsWith("@")) {
    const scope = name.split("/")[0];
    if (TOOLING_SCOPES.has(scope)) return true;
    return TOOLING_NAMES.some((pattern) => pattern.test(name.slice(scope.length + 1)));
  }
  return TOOLING_NAMES.some((pattern) => pattern.test(name));
}

function hasCondition(map, conditions) {
  if (map === null || typeof map !== "object") return false;
  if (Array.isArray(map)) return map.some((item) => hasCondition(item, conditions));
  return Object.entries(map).some(([key, value]) => conditions.includes(key) || hasCondition(value, conditions));
}

export function browserReady(manifest) {
  if (manifest.browser !== undefined && manifest.browser !== false) return true;
  if (typeof manifest.module === "string") return true;
  return hasCondition(manifest.exports, ["browser", "module"]);
}

export function nodeOnly(manifest) {
  if (manifest.gypfile || manifest.os || manifest.cpu) return true;
  if (manifest.engines?.vscode) return true;
  if (manifest.browser !== undefined) return false;
  const dependencies = Object.keys(manifest.dependencies ?? {});
  return dependencies.some((name) => NODE_ONLY_DEPENDENCIES.has(name) || name.startsWith("@types/"));
}

export function hasCode(manifest) {
  if (manifest.main === "" && !manifest.exports && !manifest.module && !manifest.browser) return false;
  const types = manifest.types ?? manifest.typings;
  const entry = manifest.main ?? manifest.module ?? manifest.exports ?? manifest.browser;
  return !(types && !entry && !manifest.files?.some((file) => /\.(c|m)?js$/.test(file)));
}

export function bundleable(manifest, curated) {
  if (!manifest || manifest.deprecated) return false;
  if (manifest.name.startsWith("@types/")) return false;
  if (curated) {
    const entry = manifest.browser || manifest.module || manifest.exports || manifest.main;
    return Boolean(entry) || !manifest.bin;
  }
  if (toolingName(manifest.name) || nodeOnly(manifest) || !hasCode(manifest)) return false;
  if (manifest.bin && !manifest.browser) return false;
  return browserReady(manifest);
}

function groupOf(version, byMinor) {
  const [major, minor] = version.split(".");
  return byMinor ? `${major}.${minor}` : major;
}

function coverageVersions(entries, total) {
  const picked = [];
  let covered = 0;
  for (const [version, count] of [...entries].sort((a, b) => b[1] - a[1] || compareVersions(b[0], a[0]))) {
    if (total === 0 || covered / total >= COVERAGE) break;
    picked.push(version);
    covered += count;
  }
  return picked;
}

function groupVersions(entries, total, byMinor) {
  const newest = {};
  const weight = {};
  for (const [version, count] of entries) {
    const key = groupOf(version, byMinor);
    if (!newest[key] || compareVersions(version, newest[key]) > 0) newest[key] = version;
    weight[key] = (weight[key] ?? 0) + count;
  }
  return Object.entries(newest)
    .filter(([key]) => total > 0 && weight[key] >= total * GROUP_SHARE)
    .sort((a, b) => weight[b[0]] - weight[a[0]] || compareVersions(b[1], a[1]))
    .map(([, version]) => version);
}

export function pickVersions(info, rank, limits, fixed) {
  if (fixed) return ascending(fixed);
  const entries = Object.entries(info.versions ?? {}).filter(([version]) => isRelease(version));
  const total = entries.reduce((sum, [, count]) => sum + count, 0);
  const counts = Object.fromEntries(entries);
  const byMinor = rank < MINOR_RANK;
  const latest = info.latest && isRelease(info.latest) ? [info.latest] : [];
  const covered = coverageVersions(entries, total).sort((a, b) => (counts[b] ?? 0) - (counts[a] ?? 0) || compareVersions(b, a));
  const groups = groupVersions(entries, total, byMinor);
  const limit = byMinor ? limits.minor : limits.major;
  return ascending([...new Set([...latest, ...covered, ...groups])].slice(0, limit));
}
