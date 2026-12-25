import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { ModuleLoader } from './module-loader';
import { RETRY_PAUSES_MS, retried } from './retry';
import { warmWorker } from './warm-worker';

const MODULE = {} as WebAssembly.Module;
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
    const { ready } = warmWorker(spawn, Promise.resolve(MODULE));
    await vi.runAllTimersAsync();
    expect(await ready).toBe(workers[1]);
    expect(workers.map((worker) => worker.terminated)).toEqual([true, false]);
  });

  it('starts no new worker after it was stopped', async () => {
    const { workers, spawn } = spawner(Number.POSITIVE_INFINITY);
    const { ready, stop } = warmWorker(spawn, Promise.resolve(MODULE));
    const failed = expect(ready).rejects.toThrow('its worker script did not load');
    await vi.advanceTimersByTimeAsync(1);
    stop();
    await vi.runAllTimersAsync();
    await failed;
    expect(workers).toHaveLength(1);
  });

  it('starts no new worker when the module cannot be loaded', async () => {
    const { workers, spawn } = spawner(0);
    const failed = expect(warmWorker(spawn, Promise.reject(new Error('no module'))).ready).rejects.toThrow('no module');
    await vi.runAllTimersAsync();
    await failed;
    expect(workers).toHaveLength(1);
  });
});
