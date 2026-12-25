import type { Page } from '@playwright/test';
import { expect, paste, pinnedMode, runAndWait, test } from './fixtures';

const RUN_WORKER = /\/assets\/run\.worker-[\w-]+\.js$/;
const LANG_WORKER = /\/assets\/lang\.worker-[\w-]+\.js$/;
const WASM = /\/assets\/wasm\/untwist_wasm_bg[\w.-]*\.wasm$/;
const BLOCKED_REQUEST = /Failed to load resource|run\.worker|lang\.worker|untwist_wasm_bg/;
const INPUT = 'console.log("a" + "b");';
const GIVE_UP_MS = 30_000;

interface Block {
  asked: number;
  failures: number;
}

async function block(page: Page, pattern: RegExp, failures: number): Promise<Block> {
  const state: Block = { asked: 0, failures };
  await page.route(pattern, (route) => {
    state.asked += 1;
    return state.asked <= state.failures ? route.abort('failed') : route.continue();
  });
  return state;
}

async function runInput(page: Page): Promise<void> {
  await runAndWait(page);
  await expect(page.locator('#output-editor .cm-content')).toContainText('console.log("ab")');
}

test.beforeEach(async ({ page }) => {
  await page.addInitScript(() => Reflect.deleteProperty(Navigator.prototype, 'serviceWorker'));
});

test.afterEach(({ pageErrors }) => {
  pageErrors.splice(0, pageErrors.length, ...pageErrors.filter((error) => !BLOCKED_REQUEST.test(error)));
});

for (const { name, pattern, failures } of [
  { name: 'the worker script fails once', pattern: RUN_WORKER, failures: 1 },
  { name: 'the worker script fails twice', pattern: RUN_WORKER, failures: 2 },
  { name: 'the wasm fails once', pattern: WASM, failures: 1 },
  { name: 'the wasm fails three times', pattern: WASM, failures: 3 },
]) {
  test(`${name} and the engine still loads`, async ({ page }) => {
    const blocked = await block(page, pattern, failures);
    await page.goto(`./${pinnedMode('')}`);
    await expect(page.locator('#run')).toBeEnabled({ timeout: GIVE_UP_MS });
    await expect(page.locator('#engine-banner')).toBeHidden();
    expect(blocked.asked).toBeGreaterThan(failures);
    await paste(page, INPUT);
    await runInput(page);
  });
}

for (const { name, pattern } of [
  { name: 'the worker script', pattern: RUN_WORKER },
  { name: 'the wasm', pattern: WASM },
]) {
  test(`${name} keeps failing, and Try again loads the engine without a reload`, async ({ page }) => {
    const blocked = await block(page, pattern, Number.POSITIVE_INFINITY);
    await page.goto(`./${pinnedMode('')}`);
    await paste(page, INPUT);
    const banner = page.locator('#engine-banner');
    await expect(banner).toBeVisible({ timeout: GIVE_UP_MS });
    await expect(banner).toContainText('The engine did not load');
    await expect(page.locator('#status-label')).toHaveText('Engine failed to load');
    await expect(page.locator('#run')).toBeDisabled();
    await page.evaluate(() => Object.assign(window, { samePage: true }));

    const askedBefore = blocked.asked;
    await page.locator('#engine-retry').click();
    await expect(banner).toBeHidden();
    await expect(banner).toBeVisible({ timeout: GIVE_UP_MS });
    expect(blocked.asked).toBeGreaterThan(askedBefore);

    blocked.failures = 0;
    await page.locator('#engine-retry').click();
    await expect(page.locator('#run')).toBeEnabled({ timeout: GIVE_UP_MS });
    await expect(banner).toBeHidden();
    expect(await page.evaluate(() => 'samePage' in window)).toBe(true);
    await expect(page.locator('#input-editor .cm-content')).toHaveText(INPUT);
    await runInput(page);
  });
}

test('a worker script that never answers is asked for again', async ({ page }) => {
  let asked = 0;
  await page.route(RUN_WORKER, (route) => {
    asked += 1;
    return asked === 1 ? undefined : route.continue();
  });
  await page.goto(`./${pinnedMode('')}`);
  await paste(page, INPUT);
  await expect(page.locator('#run')).toBeEnabled({ timeout: GIVE_UP_MS });
  await runInput(page);
});

test('a slow connection does not restart the worker', async ({ page }) => {
  test.slow();
  await page.addInitScript(() => {
    const NativeWorker = window.Worker;
    Object.assign(window, { workersMade: 0 });
    window.Worker = class extends NativeWorker {
      constructor(url: string | URL, options?: WorkerOptions) {
        super(url, options);
        if (String(url).includes('run.worker')) {
          (window as unknown as { workersMade: number }).workersMade += 1;
        }
      }
    };
  });
  for (const [pattern, ms] of [[RUN_WORKER, 13_000], [WASM, 26_000]] as const) {
    await page.route(pattern, async (route) => {
      await new Promise((resolve) => setTimeout(resolve, ms));
      await route.continue();
    });
  }
  await page.goto(`./${pinnedMode('')}`);
  await expect(page.locator('#run')).toBeEnabled({ timeout: 60_000 });
  expect(await page.evaluate(() => (window as unknown as { workersMade: number }).workersMade)).toBe(1);
});

test('Format says that the engine has not loaded, and works after Try again', async ({ page }) => {
  const blocked = await block(page, WASM, Number.POSITIVE_INFINITY);
  await page.goto(`./${pinnedMode('')}`);
  await paste(page, 'if(a)b()');
  await expect(page.locator('#engine-banner')).toBeVisible({ timeout: GIVE_UP_MS });
  await page.keyboard.press('Shift+Alt+F');
  await expect(page.locator('#input-editor .cm-notice')).toHaveText(/Not formatted: the engine has not loaded/, { timeout: GIVE_UP_MS });
  blocked.failures = 0;
  await page.locator('#engine-retry').click();
  await expect(page.locator('#run')).toBeEnabled({ timeout: GIVE_UP_MS });
  await page.locator('#input-editor .cm-content').click();
  await page.keyboard.press('Shift+Alt+F');
  await expect(page.locator('#input-editor .cm-content')).toContainText('if (a) {', { timeout: GIVE_UP_MS });
});

test('the worker script fails once between two runs and the second run still works', async ({ page }) => {
  const blocked = await block(page, RUN_WORKER, 0);
  await page.goto(`./${pinnedMode('')}`);
  await expect(page.locator('#run')).toBeEnabled({ timeout: GIVE_UP_MS });
  await paste(page, INPUT);
  blocked.failures = blocked.asked + 1;
  await runInput(page);
  await expect.poll(() => blocked.asked).toBeGreaterThanOrEqual(blocked.failures);
  await runInput(page);
});

test('a run works while the language worker keeps failing', async ({ page }) => {
  const blocked = await block(page, LANG_WORKER, Number.POSITIVE_INFINITY);
  await page.goto(`./${pinnedMode('')}`);
  await expect(page.locator('#run')).toBeEnabled({ timeout: GIVE_UP_MS });
  await paste(page, INPUT);
  await expect.poll(() => blocked.asked).toBeGreaterThan(0);
  await runInput(page);
  await runInput(page);
});
