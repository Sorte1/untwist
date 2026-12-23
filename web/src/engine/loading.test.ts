import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ModuleLoader } from './module-loader';
import { RETRY_PAUSES_MS, retried } from './retry';
import { QUIET_SECONDS } from './silence';
import { warmWorker } from './warm-worker';

const MODULE = {} as WebAssembly.Module;
const QUIET_MS = QUIET_SECONDS * 1000;
const downloaded = () => Promise.resolve();
const ALL_TRIES = RETRY_PAUSES_MS.length + 1;

function failing<T>(failures: number, value: T): { readonly task: () => Promise<T>; readonly calls: () => number } {
  let calls = 0;
  return {
    calls: () => calls,
    task: () => {
      calls += 1;
      return calls <= failures ? Promise.reject(new Error(`failure ${calls}`)) : Promise.resolve(value);
    },
  };
}

class FakeWorker {
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onerror: ((event: { message?: string }) => void) | null = null;
  terminated = false;

  constructor(readonly broken: boolean) {
    if (broken) {
      queueMicrotask(() => this.onerror?.({}));
    }
  }

  postMessage(): void {
    if (!this.broken) {
      this.onmessage?.({ data: { kind: 'ready' } });
    }
  }

  terminate(): void {
    this.terminated = true;
  }
}

function spawner(failures: number) {
  const workers: FakeWorker[] = [];
  const spawn = () => {
    const worker = new FakeWorker(workers.length < failures);
    workers.push(worker);
    return worker as unknown as Worker;
  };
  return { workers, spawn };
}

beforeEach(() => {
  vi.useFakeTimers();
});

afterEach(() => {
  vi.useRealTimers();
});

describe('retried', () => {
  it('waits longer before each new try', async () => {
    const { task, calls } = failing(RETRY_PAUSES_MS.length, 'done');
    const result = retried(task);
    for (const [index, ms] of RETRY_PAUSES_MS.entries()) {
      await vi.advanceTimersByTimeAsync(ms - 1);
      expect(calls()).toBe(index + 1);
      await vi.advanceTimersByTimeAsync(1);
      expect(calls()).toBe(index + 2);
    }
    expect(await result).toBe('done');
    expect([...RETRY_PAUSES_MS].sort((a, b) => a - b)).toEqual(RETRY_PAUSES_MS);
  });

  it('gives up with the last error', async () => {
    const { task, calls } = failing(Number.POSITIVE_INFINITY, 'done');
    const result = expect(retried(task)).rejects.toThrow(`failure ${ALL_TRIES}`);
    await vi.runAllTimersAsync();
    await result;
    expect(calls()).toBe(ALL_TRIES);
  });
});

describe('ModuleLoader', () => {
  it('loads again after it gave up, and the module promise then resolves', async () => {
    const { task, calls } = failing(ALL_TRIES, MODULE);
    const loader = new ModuleLoader(task);
    const first = expect(loader.load()).rejects.toThrow();
    await vi.runAllTimersAsync();
    await first;
    expect(await loader.load()).toBe(MODULE);
    expect(await loader.loaded).toBe(MODULE);
    await loader.load();
    expect(calls()).toBe(ALL_TRIES + 1);
  });
});

describe('warmWorker', () => {
  it('replaces a worker whose script failed', async () => {
    const { workers, spawn } = spawner(1);
    const { ready } = warmWorker(spawn, Promise.resolve(MODULE), downloaded);
    await vi.runAllTimersAsync();
    expect(await ready).toBe(workers[1]);
    expect(workers.map((worker) => worker.terminated)).toEqual([true, false]);
  });

  it('starts no new worker after it was stopped', async () => {
    const { workers, spawn } = spawner(Number.POSITIVE_INFINITY);
    const { ready, stop } = warmWorker(spawn, Promise.resolve(MODULE), downloaded);
    const failed = expect(ready).rejects.toThrow('its worker script did not load');
    await vi.advanceTimersByTimeAsync(1);
    stop();
    await vi.runAllTimersAsync();
    await failed;
    expect(workers).toHaveLength(1);
  });

  it('starts no new worker when the module cannot be loaded', async () => {
    const { workers, spawn } = spawner(0);
    const failed = expect(warmWorker(spawn, Promise.reject(new Error('no module')), downloaded).ready).rejects.toThrow('no module');
    await vi.runAllTimersAsync();
    await failed;
    expect(workers).toHaveLength(1);
  });
});

describe('a worker that gives no sign of life', () => {
  class QuietWorker extends FakeWorker {
    constructor() {
      super(false);
    }

    override postMessage(): void {}

    say(kind: string): void {
      this.onmessage?.({ data: { kind } });
    }
  }

  function quietSpawner() {
    const workers: QuietWorker[] = [];
    const spawn = () => {
      const worker = new QuietWorker();
      workers.push(worker);
      return worker as unknown as Worker;
    };
    return { workers, spawn };
  }

  it('is replaced once its script has been downloaded and it still says nothing', async () => {
    const { workers, spawn } = quietSpawner();
    const { ready } = warmWorker(spawn, Promise.resolve(MODULE), downloaded);
    await vi.advanceTimersByTimeAsync(2 * QUIET_MS - 1);
    expect(workers).toHaveLength(1);
    await vi.advanceTimersByTimeAsync(1 + (RETRY_PAUSES_MS[0] ?? 0));
    expect(workers).toHaveLength(2);
    expect(workers[0]?.terminated).toBe(true);
    workers[1]?.say('ready');
    expect(await ready).toBe(workers[1]);
  });

  it('is kept while its script is still being downloaded', async () => {
    const { workers, spawn } = quietSpawner();
    let finish: () => void = () => undefined;
    const slow = new Promise<void>((resolve) => {
      finish = resolve;
    });
    const { ready } = warmWorker(spawn, Promise.resolve(MODULE), () => slow);
    await vi.advanceTimersByTimeAsync(20 * QUIET_MS);
    finish();
    await vi.advanceTimersByTimeAsync(QUIET_MS - 1);
    workers[0]?.say('started');
    await vi.advanceTimersByTimeAsync(20 * QUIET_MS);
    workers[0]?.say('ready');
    expect(await ready).toBe(workers[0]);
    expect(workers).toHaveLength(1);
  });

  it('is kept while its script cannot be downloaded, and checked again', async () => {
    const { workers, spawn } = quietSpawner();
    const { task, calls } = failing(3, undefined);
    const { ready } = warmWorker(spawn, Promise.resolve(MODULE), task);
    await vi.advanceTimersByTimeAsync(4 * QUIET_MS);
    expect(calls()).toBe(4);
    expect(workers).toHaveLength(1);
    workers[0]?.say('ready');
    expect(await ready).toBe(workers[0]);
  });

  it('is kept while the module loads, however long that takes, once it has started', async () => {
    const { workers, spawn } = quietSpawner();
    const download = vi.fn(downloaded);
    const { ready } = warmWorker(spawn, new Promise(() => undefined), download);
    workers[0]?.say('started');
    await vi.advanceTimersByTimeAsync(100 * QUIET_MS);
    expect(workers).toHaveLength(1);
    expect(download).not.toHaveBeenCalled();
    workers[0]?.say('ready');
    expect(await ready).toBe(workers[0]);
  });

  it('is not checked any more after it was stopped', async () => {
    const { workers, spawn } = quietSpawner();
    const download = vi.fn(downloaded);
    warmWorker(spawn, Promise.resolve(MODULE), download).stop();
    await vi.advanceTimersByTimeAsync(10 * QUIET_MS);
    expect(workers).toHaveLength(1);
    expect(download).not.toHaveBeenCalled();
  });
});
