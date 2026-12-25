import { ShardDelivery } from '../engine/shard-delivery';
import { COLLECTION_FILE, LIBRARIES_DIR, parseCollection, type CollectionIndex, type CollectionShard } from './collection-format';
import { defaultFetcher, fetchContent, fetchFresh, openContentCache, type Content, type ContentSource, type Fetcher } from './content';

const FETCH_LIMIT_MS = 60_000;
const STALLED_AFTER_MS = 2_000;

export interface CollectionFiles {
  readonly base: string;
  readonly text: string;
  readonly index: CollectionIndex;
  readonly filters: Uint8Array<ArrayBuffer> | null;
}

interface Download {
  readonly content: Promise<Content>;
  readonly startedAt: number;
  readonly settled: boolean;
}

export interface FetchedShard {
  readonly bytes: Uint8Array<ArrayBuffer>;
  readonly source: ContentSource;
  readonly ms: number;
}

export function collectionUrls(files: Pick<CollectionFiles, 'base' | 'index'>): string[] {
  const filters = files.index.filters === undefined ? [] : [files.index.filters.file];
  return [...filters, ...files.index.packages.flatMap((pkg) => pkg.shards.map((shard) => shard.file))].map((file) => new URL(file, files.base).href);
}

async function prune(keep: readonly string[], base: string): Promise<void> {
  const cache = await openContentCache();
  if (cache === null) {
    return;
  }
  const wanted = new Set(keep);
  const collection = new URL(COLLECTION_FILE, base).href;
  try {
    for (const request of await cache.keys()) {
      if (request.url !== collection && !wanted.has(request.url)) {
        await cache.delete(request);
      }
    }
  } catch {
    return;
  }
}

export class LibraryCollection {
  readonly #base: string;
  readonly #fetch: Fetcher;
  #files: Promise<CollectionFiles | null> | null = null;
  readonly #shards = new Map<string, Download>();

  constructor(base: string = new URL(`${LIBRARIES_DIR}/`, document.baseURI).href, fetcher: Fetcher = defaultFetcher) {
    this.#base = base;
    this.#fetch = fetcher;
  }

  delivery(index: CollectionIndex): ShardDelivery {
    return new ShardDelivery(this, index);
  }

  files(): Promise<CollectionFiles | null> {
    if (this.#files === null) {
      const loading = this.#load();
      this.#files = loading;
      loading.then(
        (files) => {
          if (files === null && this.#files === loading) {
            this.#files = null;
          }
        },
        () => {
          if (this.#files === loading) {
            this.#files = null;
          }
        },
      );
    }
    return this.#files;
  }

  async index(): Promise<CollectionIndex | null> {
    return (await this.files())?.index ?? null;
  }

  shards(shards: readonly CollectionShard[]): Promise<(FetchedShard | null)[]> {
    return Promise.all(shards.map((shard) => this.#shard(shard).catch(() => null)));
  }

  async #shard(shard: CollectionShard): Promise<FetchedShard> {
    const started = performance.now();
    const known = this.#shards.get(shard.sha256);
    if (known !== undefined && (known.settled || started - known.startedAt < STALLED_AFTER_MS)) {
      return { bytes: (await known.content).bytes, source: 'memory', ms: performance.now() - started };
    }
    const content = await this.#download(shard, started, known ?? null);
    return { bytes: content.bytes, source: content.source, ms: performance.now() - started };
  }

  #download(shard: CollectionShard, startedAt: number, stalled: Download | null): Promise<Content> {
    const fetcher: Fetcher = stalled === null ? this.#fetch : (input, init) => this.#fetch(input, { ...init, cache: 'no-store' });
    const fresh = fetchContent(new URL(shard.file, this.#base).href, shard, fetcher, AbortSignal.timeout(FETCH_LIMIT_MS));
    const content = stalled === null ? fresh : Promise.any([stalled.content, fresh]);
    const download: Download = { content, startedAt, settled: false };
    this.#shards.set(shard.sha256, download);
    content.then(
      () => this.#replace(shard.sha256, download, { ...download, settled: true }),
      () => this.#replace(shard.sha256, download, null),
    );
    return content;
  }

  #replace(sha: string, current: Download, next: Download | null): void {
    if (this.#shards.get(sha) !== current) {
      return;
    }
    if (next === null) {
      this.#shards.delete(sha);
    } else {
      this.#shards.set(sha, next);
    }
  }

  async #load(): Promise<CollectionFiles | null> {
    const fresh = await fetchFresh(new URL(COLLECTION_FILE, this.#base).href, parseCollection, this.#fetch, AbortSignal.timeout(FETCH_LIMIT_MS));
    if (fresh === null) {
      return null;
    }
    const index = fresh.value;
    const filters = index.filters === undefined ? null : await fetchContent(new URL(index.filters.file, this.#base).href, index.filters, this.#fetch, AbortSignal.timeout(FETCH_LIMIT_MS)).then((content) => content.bytes, () => null);
    if (index.filters !== undefined && filters === null) {
      return null;
    }
    const files = { base: this.#base, text: fresh.text, index, filters };
    void prune(collectionUrls(files), this.#base);
    return files;
  }
}
