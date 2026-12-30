import { createHash } from 'node:crypto';
import { existsSync, readFileSync } from 'node:fs';
import { dirname, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { test as base, expect, type Download, type Page } from '@playwright/test';

const HERE = dirname(fileURLToPath(import.meta.url));
export const REPO = resolve(HERE, '../..');

export function repoPath(relative: string): string {
  return resolve(REPO, relative);
}

export const LIBRARY_ARGS: readonly string[] = ['--libraries', repoPath('web/dist/libraries')];

export const GAME_JS = 'fixtures/real-world/game.js';

export function skipWithoutGame(): void {
  base.skip(!existsSync(repoPath(GAME_JS)), `${GAME_JS} is not present`);
}

export function readRepo(relative: string): string {
  return readFileSync(repoPath(relative), 'utf8');
}

export function sha256(text: string): string {
  return createHash('sha256').update(text, 'utf8').digest('hex');
}

export async function paste(page: Page, text: string): Promise<void> {
  await page.locator('#input-editor .cm-content').click();
  await page.evaluate((value) => navigator.clipboard.writeText(value), text);
  await page.keyboard.press('ControlOrMeta+V');
  await page.evaluate(() => new Promise<void>((resolve) => requestAnimationFrame(() => setTimeout(resolve, 0))));
}

export async function saved(download: Download): Promise<Buffer> {
  const path = base.info().outputPath(download.suggestedFilename());
  await download.saveAs(path);
  return readFileSync(path);
}

export function pinnedMode(hash: string): string {
  if (/(^|[#&])unsafe=/.test(hash)) {
    return hash;
  }
  return hash === '' ? '#unsafe=0' : `${hash}&unsafe=0`;
}

export async function openApp(page: Page, hash = ''): Promise<void> {
  await page.goto(`./${pinnedMode(hash)}`);
  await expect(page.locator('#run')).toBeEnabled({ timeout: 30_000 });
}

export async function openSettings(page: Page): Promise<void> {
  if (!(await page.locator('#settings').isVisible())) {
    await page.locator('#settings-toggle').click();
  }
  await expect(page.locator('#settings')).toBeVisible();
}

export async function openDiagnostics(page: Page): Promise<void> {
  if (await page.locator('#diagnostics').isHidden()) {
    await page.locator('#diag-toggle').click();
  }
  await expect(page.locator('#diagnostics')).toBeVisible();
}

export async function runAndWait(page: Page): Promise<void> {
  await page.locator('#run').click();
  await expect(page.locator('#status-label')).toHaveText(/Done|Stopped by limit/, { timeout: 120_000 });
}

type WorkerWindow = Window & { untwistLoadingWorkers: Set<Worker> };

function trackWorkerLoads(): void {
  const loading = new Set<Worker>();
  (window as unknown as WorkerWindow).untwistLoadingWorkers = loading;
  window.Worker = class extends Worker {
    constructor(url: string | URL, options?: WorkerOptions) {
      super(url, options);
      loading.add(this);
      for (const type of ['message', 'error']) {
        this.addEventListener(type, () => loading.delete(this), { once: true });
      }
    }

    override terminate(): void {
      loading.delete(this);
      super.terminate();
    }
  };
}

export async function workersLoaded(page: Page): Promise<void> {
  await page.waitForFunction(() => (window as unknown as WorkerWindow).untwistLoadingWorkers.size === 0, null, { timeout: 30_000 });
}

export async function reloadPage(page: Page): Promise<void> {
  await workersLoaded(page);
  await page.reload();
}

const ABORTED_WORKER_LOAD = /\/assets\/lang\.worker-[\w-]+\.js due to access control checks/;
const ABORTED_DRIVER_WORKER = /NS_BINDING_ABORTED: .*chrome:\/\/juggler\/content\/content\/WorkerMain\.js/;

function isAbortedWorkerLoad(text: string): boolean {
  return ABORTED_WORKER_LOAD.test(text) || ABORTED_DRIVER_WORKER.test(text);
}

type Fixtures = { pageErrors: string[]; githubApi: void; workerLoads: void };
type Options = { routeGithub: boolean };

export const GITHUB_API = 'https://api.github.com/**';
export const STUB_STARS = 321;
const STARS_KEY = 'untwist.githubStars';

export const test = base.extend<Fixtures & Options>({
  routeGithub: [false, { option: true }],
  githubApi: [
    async ({ context, routeGithub }, use) => {
      if (routeGithub) {
        await context.route(GITHUB_API, (route) => route.fulfill({ json: { stargazers_count: STUB_STARS } }));
      } else {
        await context.addInitScript(([key, count]) => localStorage.setItem(key, JSON.stringify({ count, at: Date.now() })), [STARS_KEY, STUB_STARS] as const);
      }
      await use();
    },
    { auto: true },
  ],
  workerLoads: [
    async ({ page }, use) => {
      await page.addInitScript(trackWorkerLoads);
      await use();
    },
    { auto: true },
  ],
  pageErrors: [
    async ({ page }, use) => {
      const errors: string[] = [];
      page.on('pageerror', (error) => {
        if (!isAbortedWorkerLoad(error.message)) {
          errors.push(error.message);
        }
      });
      page.on('console', (message) => {
        if (message.type() === 'error' && !isAbortedWorkerLoad(message.text())) {
          errors.push(message.text());
        }
      });
      await use(errors);
      expect(errors, 'page errors').toEqual([]);
    },
    { auto: true },
  ],
});

export { expect };
