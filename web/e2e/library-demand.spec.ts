import { createHash } from 'node:crypto';
import type { Page, Route } from '@playwright/test';
import { expect, readRepo, repoPath, test } from './fixtures';
import { serveDist, type DistServer } from './serve-dist';

const INPUT = 'fixtures/libraries/core-js/rollup-cjs.terser.js';
const SHARDS = /\/libraries\/shards\/[0-9a-f]{64}\.utl$/;
const COLLECTION = /\/libraries\/collection\.json$/;
const FINISHED = /Done|Stopped by limit/;
const WAIT_LIMIT_MS = 15_000;
const HELD_MS = 1_500;
const STALLED_MS = 2_500;
const NAMED = /core-js 3\.[\d.–]+: internals\//;

type Answer = (route: Route) => Promise<void> | void;

let server: DistServer;

test.beforeAll(async () => {
  server = await serveDist(repoPath('web/dist'));
});

test.afterAll(async () => {
  await server.close();
});

test.use({ routeGithub: false });

async function open(page: Page, isolated: boolean): Promise<void> {
  await page.addInitScript(() => {
    delete (Navigator.prototype as { serviceWorker?: unknown }).serviceWorker;
  });
  await page.goto(`${isolated ? server.url : './'}#libs=1&unsafe=0`);
  await expect(page.locator('#run')).toBeEnabled({ timeout: 30_000 });
  expect(await page.evaluate(() => self.crossOriginIsolated)).toBe(isolated);
}

async function start(page: Page): Promise<void> {
  await page.locator('#open-file-input').setInputFiles({ name: 'input.js', mimeType: 'text/javascript', buffer: Buffer.from(readRepo(INPUT)) });
}

async function finished(page: Page): Promise<void> {
  await expect(page.locator('#status-label')).toHaveText(FINISHED, { timeout: 90_000 });
}

async function outputHash(page: Page): Promise<string> {
  return createHash('sha256').update(await page.locator('#output-editor').innerText()).digest('hex');
}

function takeNetworkErrors(errors: string[]): void {
  expect(errors.filter((error) => !/failed to load|libraries\/|NetworkError/i.test(error))).toEqual([]);
  errors.length = 0;
}

const ANSWERS: ReadonlyArray<{ readonly name: string; readonly answer: Answer }> = [
  { name: 'failed', answer: (route) => route.abort('failed') },
  { name: 'missing', answer: (route) => route.fulfill({ status: 404, body: '' }) },
  { name: 'corrupt', answer: (route) => route.fulfill({ status: 200, contentType: 'application/octet-stream', body: Buffer.from('not a table') }) },
];

for (const isolated of [true, false]) {
  test.describe(isolated ? 'an isolated page' : 'a page without isolation', () => {
    test('loads the wanted shard once and says nothing about missing data', async ({ page }) => {
      const responses: string[] = [];
      page.on('response', (response) => {
        if (SHARDS.test(response.url())) {
          responses.push(`${response.status()} ${isolated ? response.headers()['cache-control'] : ''}`.trim());
        }
      });
      await open(page, isolated);
      await start(page);
      await finished(page);
      expect(responses).toEqual([isolated ? '200 public, max-age=31536000, immutable' : '200']);
      await expect(page.locator('#output-editor')).toContainText(NAMED);
      await expect(page.locator('#libraries-banner')).toBeHidden();
      const first = await outputHash(page);
      await page.locator('#run').click();
      await finished(page);
      expect(await outputHash(page)).toBe(first);
      expect(responses).toHaveLength(1);
    });

    test('waits for a slow shard and shows which one it fetches', async ({ page }) => {
      await page.route(SHARDS, async (route) => {
        await new Promise((resolve) => setTimeout(resolve, HELD_MS));
        await route.continue();
      });
      await open(page, isolated);
      await start(page);
      await expect(page.locator('#running-stage')).toHaveText(/^Fetching library tables: core-js \([\d.]+ (KB|MB)\)…$/);
      await finished(page);
      await expect(page.locator('#output-editor')).toContainText(NAMED);
      await expect(page.locator('#libraries-banner')).toBeHidden();
    });

    for (const { name, answer } of ANSWERS) {
      test(`finishes without a ${name} shard, says so, and a rerun gets it`, async ({ page, pageErrors }) => {
        await page.route(SHARDS, answer);
        await open(page, isolated);
        await start(page);
        await finished(page);
        const banner = page.locator('#libraries-banner');
        await expect(banner).toContainText('Library data was missing for this run (not loaded: core-js). Running again may give a different result.');
        await expect(page.locator('#output-editor')).not.toContainText(NAMED);
        await page.unroute(SHARDS);
        await page.locator('#libraries-rerun').click();
        await expect(banner).toBeHidden({ timeout: 90_000 });
        await expect(page.locator('#output-editor')).toContainText(NAMED);
        takeNetworkErrors(pageErrors);
      });
    }

    test('stops waiting for a shard that never answers', async ({ page }) => {
      await page.route(SHARDS, () => undefined);
      await open(page, isolated);
      const started = Date.now();
      await start(page);
      await finished(page);
      expect(Date.now() - started).toBeGreaterThanOrEqual(WAIT_LIMIT_MS);
      await expect(page.locator('#libraries-banner')).toContainText('not loaded: core-js');
      await page.unroute(SHARDS);
      await page.locator('#libraries-rerun').click();
      await expect(page.locator('#output-editor')).toContainText(NAMED, { timeout: 90_000 });
      await expect(page.locator('#libraries-banner')).toBeHidden();
    });

    test('cancels while it waits for a shard, and runs again', async ({ page }) => {
      await page.route(SHARDS, () => undefined);
      await open(page, isolated);
      await start(page);
      await expect(page.locator('#running-stage')).toHaveText(/^Fetching library tables/);
      await page.locator('#cancel').click();
      await expect(page.locator('#status-label')).toHaveText('Cancelled', { timeout: 2_000 });
      await page.unroute(SHARDS);
      await page.waitForTimeout(STALLED_MS);
      await page.locator('#run').click();
      await finished(page);
      await expect(page.locator('#output-editor')).toContainText(NAMED);
      await expect(page.locator('#libraries-banner')).toBeHidden();
    });

    test('says so when the collection itself cannot be read', async ({ page, pageErrors }) => {
      await page.route(COLLECTION, (route) => route.abort('failed'));
      await open(page, isolated);
      await start(page);
      await finished(page);
      await expect(page.locator('#libraries-banner')).toContainText('the library collection could not be read');
      takeNetworkErrors(pageErrors);
    });
  });
}
