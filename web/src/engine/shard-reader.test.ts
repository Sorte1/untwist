import { describe, expect, it } from 'vitest';
import { COLLECTION_SCHEMA, type CollectionIndex } from '../libraries/collection-format';
import { deliver, type Mailbox } from './shard-mailbox';
import { ShardReader } from './shard-reader';

const shard = (letter: string, bytes: number) => ({ file: `shards/${letter.repeat(64)}.utl`, bytes, sha256: letter.repeat(64), versions: '', rows: 1 });
const A = shard('a', 3);
const B = shard('b', 5);
const INDEX: CollectionIndex = {
  schema: COLLECTION_SCHEMA,
  version: 'test',
  shape_epoch: 1,
  untwist: '',
  packages: [{ id: 'one', label: 'one', versions: [], keys: [], shards: [A, B] }],
};
const content = (...bytes: number[]) => ({ bytes: new Uint8Array(bytes), source: 'cache' as const, ms: 0 });

function reader(onSend: (mailbox: Mailbox) => void, waits: number[] = []) {
  let clock = 0;
  return new ShardReader({
    index: INDEX,
    send: onSend,
    now: () => clock,
    wait: (_states, _slot, ms) => {
      waits.push(ms);
      clock += ms;
    },
    budgetMs: 100,
    lateMs: 10,
  });
}

describe('reading shards in the middle of a run', () => {
  it('hands over the delivered bytes of each shard', () => {
    const subject = reader((mailbox) => {
      deliver(mailbox, mailbox.shards[0]!, content(1, 2, 3));
      deliver(mailbox, mailbox.shards[1]!, content(4, 5, 6, 7, 8));
    });
    subject.prepare([A.sha256, B.sha256]);
    expect([...(subject.read(B.sha256) ?? [])]).toEqual([4, 5, 6, 7, 8]);
    expect([...(subject.read(A.sha256) ?? [])]).toEqual([1, 2, 3]);
    expect(subject.loaded).toEqual([B.sha256, A.sha256]);
  });

  it('goes on without a shard that failed or has the wrong length', () => {
    const waits: number[] = [];
    const subject = reader((mailbox) => {
      deliver(mailbox, mailbox.shards[0]!, null);
      deliver(mailbox, mailbox.shards[1]!, content(1));
    }, waits);
    subject.prepare([A.sha256, B.sha256]);
    expect(subject.read(A.sha256)).toBeUndefined();
    expect(subject.read(B.sha256)).toBeUndefined();
    expect(waits).toEqual([]);
    expect(subject.failed).toEqual([A.sha256, B.sha256]);
  });

  it('spends one waiting budget over the whole run when nothing answers', () => {
    const waits: number[] = [];
    const subject = reader(() => undefined, waits);
    subject.prepare([A.sha256, B.sha256]);
    expect(subject.read(A.sha256)).toBeUndefined();
    expect(subject.read(B.sha256)).toBeUndefined();
    expect(waits).toEqual([100]);
    expect(subject.waitedMs).toBe(100);
  });

  it('still waits a moment for shards it asks for after the budget is gone', () => {
    const waits: number[] = [];
    const subject = reader(() => undefined, waits);
    subject.prepare([A.sha256]);
    subject.read(A.sha256);
    subject.prepare([B.sha256]);
    expect(subject.read(B.sha256)).toBeUndefined();
    expect(waits).toEqual([100, 10]);
  });

  it('asks once for each shard the collection owns', () => {
    const sent: Mailbox[] = [];
    const subject = reader((mailbox) => sent.push(mailbox));
    subject.prepare([A.sha256, 'f'.repeat(64)]);
    subject.prepare([A.sha256]);
    expect(sent.map((mailbox) => mailbox.shards.map((entry) => entry.shard.sha256))).toEqual([[A.sha256]]);
    expect(subject.read('f'.repeat(64))).toBeUndefined();
  });
});
