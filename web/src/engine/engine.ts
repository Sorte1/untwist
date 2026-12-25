import wasmUrl from './pkg/untwist_wasm_bg.wasm?url';
import runWorkerUrl from './run.worker.ts?worker&url';
import type { LibraryTablesUsed, RunResult, WorkerReply } from './types';
import type { SuppliedWasm } from '../wasm/wasm';
import type { CollectionFiles, FetchedShard } from '../libraries/collection';
import type { LibraryClient } from '../libraries/lazy';
import type { CollectionShard } from '../libraries/collection-format';
import type { ShardDelivery } from './shard-delivery';
import { ModuleLoader } from './module-loader';
import { LIBRARY_WAIT_MS, withinLimit } from './time-limit';
import { warmWorker, type Warm } from './warm-worker';
import { MARK, tablesOn, type StageMark } from '../progress';

export const SPLIT_LATER = 'split-later';
export const REPORT_EXTRAS = `refusals strings links ${SPLIT_LATER}`;

export class Cancelled extends Error {
  constructor() {
    super('cancelled');
  }
}

type RunFinished = Extract<WorkerReply, { kind: 'done' }>['result'];

type Finished = Extract<WorkerReply, { kind: 'done' | 'trap' }> & { readonly wallMs: number };

export type OnProgress = (mark: StageMark) => void;

export type OnSplit = (assumed: boolean) => void;

const NO_PROGRESS: OnProgress = () => undefined;

interface OpenedLibraries {
  readonly files: CollectionFiles;
  readonly delivery: () => ShardDelivery;
}

async function opened(client: LibraryClient): Promise<OpenedLibraries | null> {
  const files = await client.files();
  return files === null ? null : { files, delivery: await client.deliveries(files.index) };
}

interface Attempt {
  readonly flags: string;
  readonly extras: string;
  readonly wasm: readonly SuppliedWasm[];
  readonly onProgress: OnProgress;
  readonly libraries: OpenedLibraries | null;
  readonly onSplit: OnSplit | null;
}

function marker(onProgress: OnProgress): (name: string) => void {
  return (name) => onProgress({ name, at: performance.now() });
}

export const NO_COLLECTION: LibraryTablesUsed = {
  collection: '',
  error: 'the library collection could not be read',
  fetched: [],
  failed: [],
  reran: false,
  scanMs: 0,
  loadMs: 0,
};

function withTimings(result: RunFinished, delivery: ShardDelivery | null): RunFinished {
  const used = result.libraryTables;
  return used === undefined || used.timings !== undefined || delivery === null ? result : { ...result, libraryTables: { ...used, timings: delivery.timings() } };
}

interface Current {
  readonly warm: Warm;
  readonly worker: Worker | null;
  readonly reject: (error: Error) => void;
}

async function compile(url: string): Promise<WebAssembly.Module> {
  try {
    return await WebAssembly.compileStreaming(fetch(url));
  } catch {
    const response = await fetch(url);
    if (!response.ok) {
      throw new Error(`the server answered ${response.status}`);
    }
    return WebAssembly.compile(await response.arrayBuffer());
  }
}

export class Engine {
  readonly #load: () => Promise<WebAssembly.Module>;
  readonly module: Promise<WebAssembly.Module>;
  readonly #keepWarm: boolean;
  readonly #libraries: LibraryClient | null;
  #warm: Warm | null = null;
  #current: Current | null = null;
  #hinting: Worker | null = null;
  #generation = 0;

  constructor(source: string | Promise<WebAssembly.Module> = wasmUrl, keepWarm = true, libraries: LibraryClient | null = null) {
    if (typeof source === 'string') {
      const loader = new ModuleLoader(() => compile(source));
      this.module = loader.loaded;
      this.#load = () => loader.load();
      void loader.load();
    } else {
      this.module = source;
      this.#load = () => source;
    }
    this.#keepWarm = keepWarm;
    this.#libraries = libraries;
  }

  ready(): Promise<void> {
    return this.#prewarm().ready.then(() => undefined);
  }

  get running(): boolean {
    return this.#current !== null;
  }

  async run(source: string, flags: string, onProgress: OnProgress = NO_PROGRESS, extras = REPORT_EXTRAS, wasm: readonly SuppliedWasm[] = [], onSplit: OnSplit | null = null): Promise<RunResult> {
    this.#dropHint();
    const generation = this.#generation;
    const collection = tablesOn(flags) ? this.#libraries : null;
    const libraries = collection === null ? null : await withinLimit(opened(collection), LIBRARY_WAIT_MS, null).catch(() => null);
    this.#stillCurrent(generation);
    const result = await this.#runTrapped(source, { flags, extras, wasm, onProgress, libraries, onSplit });
    return collection !== null && libraries === null ? { ...result, libraryTables: NO_COLLECTION } : result;
  }

  #sendShards(worker: Worker, request: number, shards: readonly CollectionShard[]): void {
    const answer = (results: readonly (FetchedShard | null)[]) => {
      if (this.#current?.worker === worker) {
        worker.postMessage({ kind: 'shards', request, results });
      }
    };
    const collection = this.#libraries;
    if (collection === null) {
      answer(shards.map(() => null));
      return;
    }
    const one = (shard: CollectionShard) =>
      withinLimit(
        collection.shards([shard]).then(([content]) => content ?? null),
        LIBRARY_WAIT_MS,
        null,
      ).catch(() => null);
    Promise.all(shards.map(one)).then(answer, () => answer(shards.map(() => null)));
  }

  #stillCurrent(generation: number): void {
    if (generation !== this.#generation) {
      throw new Cancelled();
    }
  }

  async #runTrapped(source: string, attempt: Attempt): Promise<RunResult> {
    const first = await this.#runOnce(source, attempt, false);
    if (first.kind === 'done') {
      return { ...first.result, trap: null, workerMs: first.wallMs };
    }
    marker(attempt.onProgress)(MARK.retry);
    const refused = await this.#runOnce(source, attempt, true);
    if (refused.kind !== 'done') {
      throw new Error(`the refused re-run trapped too: ${refused.message}`);
    }
    return { ...refused.result, trap: first.trap, workerMs: first.wallMs + refused.wallMs };
  }

  #dropHint(): void {
    this.#hinting?.terminate();
    this.#hinting = null;
  }

  #askSplit(worker: Worker, onSplit: OnSplit): void {
    this.#hinting = worker;
    const answer = (assumed: boolean) => {
      if (this.#hinting === worker) {
        this.#dropHint();
        onSplit(assumed);
      }
    };
    worker.onmessage = (event: MessageEvent<WorkerReply>) => {
      if (event.data.kind === 'split') {
        answer(event.data.assumed);
      }
    };
    worker.onerror = () => answer(false);
    worker.postMessage({ kind: 'split' });
  }

  cancel(): void {
    this.#generation += 1;
    this.#dropHint();
    const current = this.#current;
    if (current === null) {
      return;
    }
    this.#current = null;
    current.warm.stop();
    current.reject(new Cancelled());
    this.#rewarm();
  }

  #rewarm(): void {
    if (this.#keepWarm) {
      this.#prewarm();
    }
  }

  #prewarm(): Warm {
    if (this.#warm !== null) {
      return this.#warm;
    }
    const warm = warmWorker(
      () => new Worker(runWorkerUrl, { type: 'module' }),
      this.#load(),
      async () => (await fetch(runWorkerUrl)).arrayBuffer(),
    );
    warm.ready.catch(() => {
      if (this.#warm === warm) {
        this.#warm = null;
      }
    });
    this.#warm = warm;
    return warm;
  }

  async #runOnce(source: string, attempt: Attempt, refused: boolean): Promise<Finished> {
    const { flags, extras, wasm, onProgress, libraries, onSplit } = attempt;
    let hinting = false;
    const delivery = libraries?.delivery() ?? null;
    marker(onProgress)(MARK.start);
    const warm = this.#prewarm();
    this.#warm = null;
    try {
      const finished = await new Promise<Finished>((resolve, reject) => {
        this.#current = { warm, worker: null, reject };
        const start = (worker: Worker) => {
          if (this.#current?.warm !== warm) {
            return;
          }
          this.#current = { warm, worker, reject };
          const posted = performance.now();
          worker.onmessage = (event: MessageEvent<WorkerReply>) => {
            const reply = event.data;
            if (reply.kind === 'stage') {
              onProgress({ name: reply.name, at: reply.at - performance.timeOrigin });
            } else if (reply.kind === 'fetch-shards') {
              this.#sendShards(worker, reply.request, reply.shards);
            } else if (reply.kind === 'read-shards') {
              delivery?.fill(reply.mailbox, () => this.#current?.worker === worker);
            } else if (reply.kind === 'done') {
              performance.mark('untwist:result-received');
              resolve({ ...reply, result: withTimings(reply.result, delivery), wallMs: performance.now() - posted });
            } else if (reply.kind === 'trap') {
              performance.mark('untwist:result-received');
              resolve({ ...reply, wallMs: performance.now() - posted });
            } else if (reply.kind === 'failed') {
              reject(new Error(reply.message));
            }
          };
          worker.onerror = (event) => reject(new Error(event.message));
          worker.postMessage({ kind: 'run', source, flags, refused, extras, wasm, libraries: libraries?.files ?? null });
        };
        warm.ready.then(start, reject);
      });
      if (finished.kind === 'done' && onSplit !== null) {
        hinting = true;
        this.#askSplit(await warm.ready, onSplit);
      }
      return finished;
    } finally {
      if (!hinting) {
        warm.stop();
      }
      if (this.#current?.warm === warm) {
        this.#current = null;
      }
      this.#rewarm();
    }
  }
}
