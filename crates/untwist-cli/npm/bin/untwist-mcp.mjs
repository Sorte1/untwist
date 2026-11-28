#!/usr/bin/env node
import { locate, run } from '../lib/launcher.mjs';

try {
  run(await locate(), process.argv.slice(2));
} catch (error) {
  process.stderr.write(`untwist-mcp: ${error.message}\n`);
  process.exit(1);
}
