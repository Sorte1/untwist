import type { FetchedShard } from '../libraries/collection';
import type { CollectionShard } from '../libraries/collection-format';

const WAITING = 0;
const DELIVERED = 1;
const FAILED = 2;
const WORD = Int32Array.BYTES_PER_ELEMENT;

export interface MailboxShard {
  readonly shard: CollectionShard;
  readonly slot: number;
  readonly offset: number;
}

export interface Mailbox {
  readonly buffer: SharedArrayBuffer;
  readonly shards: readonly MailboxShard[];
}

export type MailboxWait = (states: Int32Array<SharedArrayBuffer>, slot: number, ms: number) => void;

export const blockingWait: MailboxWait = (states, slot, ms) => {
  Atomics.wait(states, slot, WAITING, ms);
};

export function mailboxSupported(): boolean {
  return typeof SharedArrayBuffer !== 'undefined' && globalThis.crossOriginIsolated === true;
}

function statesOf(mailbox: Mailbox): Int32Array<SharedArrayBuffer> {
  return new Int32Array(mailbox.buffer, 0, mailbox.shards.length);
}

export function createMailbox(shards: readonly CollectionShard[]): Mailbox {
  const header = shards.length * WORD;
  const ends = shards.reduce<readonly number[]>((sums, shard) => [...sums, (sums.at(-1) ?? header) + shard.bytes], []);
  return {
    buffer: new SharedArrayBuffer(ends.at(-1) ?? header),
    shards: shards.map((shard, slot) => ({ shard, slot, offset: ends[slot - 1] ?? header })),
  };
}

export function deliver(mailbox: Mailbox, entry: MailboxShard, content: FetchedShard | null): void {
  const fits = content !== null && content.bytes.length === entry.shard.bytes;
  if (fits) {
    new Uint8Array(mailbox.buffer, entry.offset, entry.shard.bytes).set(content.bytes);
  }
  const states = statesOf(mailbox);
  Atomics.store(states, entry.slot, fits ? DELIVERED : FAILED);
  Atomics.notify(states, entry.slot);
}

export function receive(mailbox: Mailbox, sha256: string, waitMs: number, wait: MailboxWait = blockingWait): Uint8Array<ArrayBuffer> | null {
  const entry = mailbox.shards.find(({ shard }) => shard.sha256 === sha256);
  if (entry === undefined) {
    return null;
  }
  const states = statesOf(mailbox);
  if (Atomics.load(states, entry.slot) === WAITING && waitMs > 0) {
    wait(states, entry.slot, waitMs);
  }
  if (Atomics.load(states, entry.slot) !== DELIVERED) {
    return null;
  }
  return new Uint8Array(mailbox.buffer, entry.offset, entry.shard.bytes).slice() as Uint8Array<ArrayBuffer>;
}
