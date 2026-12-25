import type { CollectionFiles, FetchedShard } from '../libraries/collection';
import type { CollectionShard } from '../libraries/collection-format';
import type { ContentSource } from '../libraries/content';
import type { Mailbox } from './shard-mailbox';
import type { SuppliedWasm } from '../wasm/wasm';

export type TrapKind = 'stack' | 'other';

export interface RunFields {
  readonly stdout: string;
  readonly stderr: string;
  readonly code: number;
  readonly limits: string;
}

export interface RunResult extends RunFields {
  readonly report: string;
  readonly bundleJson: string | null;
  readonly modules: readonly string[];
  readonly trap: TrapKind | null;
  readonly engineMs: number;
  readonly memoryBytes: number;
  readonly workerMs: number;
  readonly snapshots?: readonly (string | null)[];
  readonly decodedStrings?: string;
  readonly decodedCount?: number;
  readonly links?: string;
  readonly wasm?: string;
  readonly svelte?: string;
  readonly wasmBytes?: readonly Uint8Array<ArrayBuffer>[];
  readonly tablesLoaded?: string;
  readonly libraryTables?: LibraryTablesUsed;
}

export interface TableTiming {
  readonly id: string;
  readonly bytes: number;
  readonly ms: number;
  readonly source: ContentSource | null;
}

export interface LibraryTablesUsed {
  readonly collection: string;
  readonly error: string;
  readonly fetched: readonly string[];
  readonly failed: readonly string[];
  readonly reran: boolean;
  readonly scanMs: number;
  readonly loadMs: number;
  readonly timings?: readonly TableTiming[];
}

export type WorkerRequest =
  | { readonly kind: 'init'; readonly module: WebAssembly.Module }
  | { readonly kind: 'run'; readonly source: string; readonly flags: string; readonly refused: boolean; readonly extras: string; readonly wasm: readonly SuppliedWasm[]; readonly libraries: CollectionFiles | null }
  | { readonly kind: 'split' }
  | { readonly kind: 'shards'; readonly request: number; readonly results: readonly (FetchedShard | null)[] };

export type WorkerReply =
  | { readonly kind: 'started' }
  | { readonly kind: 'ready' }
  | { readonly kind: 'stage'; readonly name: string; readonly at: number }
  | { readonly kind: 'fetch-shards'; readonly request: number; readonly shards: readonly CollectionShard[] }
  | { readonly kind: 'read-shards'; readonly mailbox: Mailbox }
  | { readonly kind: 'failed'; readonly message: string }
  | { readonly kind: 'split'; readonly assumed: boolean }
  | { readonly kind: 'trap'; readonly trap: TrapKind; readonly message: string }
  | { readonly kind: 'done'; readonly result: Omit<RunResult, 'trap' | 'workerMs'> };
