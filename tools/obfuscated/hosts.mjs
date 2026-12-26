const CONSOLE_KEYS = '["log", "warn", "info", "error", "exception", "table", "trace"]';

export const CONSOLE_MARK = "console-written";
export const HOST_PRELOAD = 'globalThis.document = { domain: "example.com", location: { hostname: "example.com", href: "https://example.com/" } };\n';
export const PINNED_CONSOLE = `for (const key of ${CONSOLE_KEYS}) Object.defineProperty(console, key, { value: console[key] ?? console.log, writable: false, configurable: false });\n`;
export const WATCHED_CONSOLE = `{ const mark = require("node:path").join(process.cwd(), "${CONSOLE_MARK}"); for (const key of ${CONSOLE_KEYS}) { let value = console[key]; Object.defineProperty(console, key, { get: () => value, set: (next) => { if (next !== value) require("node:fs").writeFileSync(mark, key); value = next; }, configurable: true }); } }\n`;
