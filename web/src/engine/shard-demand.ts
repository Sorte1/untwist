import type { CollectionFiles } from '../libraries/collection';
import { shardOwner } from '../libraries/collection-format';
import { sizeLabel } from '../dom';
import { tablesMark } from '../progress';
import type { Mailbox, MailboxWait } from './shard-mailbox';
import { ShardReader } from './shard-reader';
import type { OwnedShard } from './table-timing';
import type { LibraryTablesUsed } from './types';

export interface ShardHooks {
  untwistPrepareShards?: (hashes: readonly string[]) => void;
  untwistReadShard?: (sha: string) => Uint8Array<ArrayBuffer> | undefined;
}

export interface DemandOptions {
  readonly files: CollectionFiles;
  readonly hooks: ShardHooks;
  readonly send: (mailbox: Mailbox) => void;
  readonly fetching: (mark: string) => void;
  readonly fetched: () => void;
  readonly wait?: MailboxWait;
  readonly budgetMs?: number;
}

function failuresOf(json: string): string[] {
  try {
    const parsed: unknown = JSON.parse(json);
    return Array.isArray(parsed) ? parsed.filter((failure): failure is string => typeof failure === 'string') : [];
  } catch {
    return [json];
  }
}

export class ShardDemand {
  readonly #files: CollectionFiles;
  readonly #reader: ShardReader;

  constructor({ files, hooks, send, fetching, fetched, ...waiting }: DemandOptions) {
    this.#files = files;
    const announce = (mailbox: Mailbox) => {
      fetching(tablesMark(this.#owners(mailbox.shards.map(({ shard }) => shard.sha256)).map(({ pkg, shard }) => ({ label: pkg.label, bytes: shard.bytes })), sizeLabel));
      send(mailbox);
    };
    const reader = new ShardReader({ index: files.index, send: announce, ...waiting });
    this.#reader = reader;
    hooks.untwistPrepareShards = (hashes) => reader.prepare(hashes);
    hooks.untwistReadShard = (sha) => {
      const bytes = reader.read(sha);
      if (reader.unread === 0) {
        fetched();
      }
      return bytes;
    };
  }

  used(error: string, engineFailures: string): LibraryTablesUsed {
    const failures = failuresOf(engineFailures);
    const failed = [...new Set([...this.#ids(this.#reader.failed), ...this.#named(failures)])];
    return {
      collection: this.#files.index.version,
      error,
      fetched: this.#ids(this.#reader.loaded).filter((id) => !failed.includes(id)),
      failed,
      reran: false,
      scanMs: 0,
      loadMs: this.#reader.waitedMs,
    };
  }

  #named(failures: readonly string[]): string[] {
    const { packages } = this.#files.index;
    return failures.flatMap((failure) => packages.filter((pkg) => pkg.shards.some(({ sha256 }) => failure.includes(sha256))).map(({ id }) => id));
  }

  #owners(hashes: readonly string[]): OwnedShard[] {
    return hashes.map((sha) => shardOwner(this.#files.index, sha)).filter((owner): owner is OwnedShard => owner !== null);
  }

  #ids(hashes: readonly string[]): string[] {
    return [...new Set(this.#owners(hashes).map(({ pkg }) => pkg.id))];
  }
}
