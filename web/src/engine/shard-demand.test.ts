import { describe, expect, it } from 'vitest';
import type { CollectionFiles, FetchedShard } from '../libraries/collection';
import { COLLECTION_SCHEMA, type CollectionIndex, type CollectionShard } from '../libraries/collection-format';
import { ShardDelivery } from './shard-delivery';
import { ShardDemand, type ShardHooks } from './shard-demand';
import type { Mailbox } from './shard-mailbox';

const shard = (letter: string, bytes: number): CollectionShard => ({ file: `shards/${letter.repeat(64)}.utl`, bytes, sha256: letter.repeat(64), versions: '', rows: 1 });
const VUE = shard('a', 2);
const VUE_OLD = shard('b', 3);
const LODASH = shard('c', 1);
const INDEX: CollectionIndex = {
  schema: COLLECTION_SCHEMA,
  version: 'test',
  shape_epoch: 1,
  untwist: '',
  packages: [
    { id: 'vue', label: 'vue', versions: [], keys: [], shards: [VUE, VUE_OLD] },
    { id: 'lodash', label: 'lodash', versions: [], keys: [], shards: [LODASH] },
  ],
};
const FILES: CollectionFiles = { base: 'https://untwist.test/libraries/', text: '{}', index: INDEX, filters: null };
const settled = () => new Promise((resolve) => setTimeout(resolve, 0));

function demanded(missing: readonly CollectionShard[] = []) {
  const hooks: ShardHooks = {};
  const marks: string[] = [];
  const client = {
    shards: async (shards: readonly CollectionShard[]): Promise<(FetchedShard | null)[]> =>
      shards.map((one) => (missing.includes(one) ? null : { bytes: new Uint8Array(one.bytes).fill(7), source: 'network' as const, ms: 4 })),
  };
  const delivery = new ShardDelivery(client, INDEX);
  const sent: Mailbox[] = [];
  const demand = new ShardDemand({
    files: FILES,
    hooks,
    send: (mailbox) => {
      sent.push(mailbox);
      delivery.fill(mailbox, () => true);
    },
    fetching: (mark) => marks.push(mark),
    fetched: () => marks.push('back'),
    wait: () => undefined,
  });
  return { hooks, marks, demand, delivery, sent };
}

describe('library shards wanted during a run', () => {
  it('names the tables while they are fetched, and goes back to the stage after the last one', async () => {
    const { hooks, marks, demand, delivery } = demanded();
    hooks.untwistPrepareShards?.([VUE.sha256, VUE_OLD.sha256, LODASH.sha256]);
    await settled();
    expect([...(hooks.untwistReadShard?.(VUE.sha256) ?? [])]).toEqual([7, 7]);
    hooks.untwistReadShard?.(VUE_OLD.sha256);
    expect(marks).toEqual(['tables:vue (2 B), vue (3 B), lodash (1 B)']);
    hooks.untwistReadShard?.(LODASH.sha256);
    expect(marks.at(-1)).toBe('back');
    expect(demand.used('', '[]')).toMatchObject({ collection: 'test', error: '', fetched: ['vue', 'lodash'], failed: [] });
    expect(delivery.timings()).toEqual([
      { id: 'vue', bytes: 5, ms: 8, source: 'network' },
      { id: 'lodash', bytes: 1, ms: 4, source: 'network' },
    ]);
  });

  it('reports a package as failed when one of its shards did not arrive', async () => {
    const { hooks, demand } = demanded([VUE_OLD]);
    hooks.untwistPrepareShards?.([VUE.sha256, VUE_OLD.sha256]);
    await settled();
    hooks.untwistReadShard?.(VUE.sha256);
    expect(hooks.untwistReadShard?.(VUE_OLD.sha256)).toBeUndefined();
    expect(demand.used('', '[]')).toMatchObject({ fetched: [], failed: ['vue'] });
  });

  it('reports a shard the engine rejected as failed', async () => {
    const { hooks, demand } = demanded();
    hooks.untwistPrepareShards?.([VUE.sha256, LODASH.sha256]);
    await settled();
    hooks.untwistReadShard?.(VUE.sha256);
    hooks.untwistReadShard?.(LODASH.sha256);
    expect(demand.used('', JSON.stringify([`${LODASH.file}: not a table`]))).toMatchObject({ fetched: ['vue'], failed: ['lodash'] });
  });

  it('reports a shard that could not even be asked for', () => {
    const { demand } = demanded();
    expect(demand.used('', JSON.stringify([`${VUE.file}: the page did not deliver it`]))).toMatchObject({ fetched: [], failed: ['vue'] });
  });

  it('gives nothing to a run that was cancelled', async () => {
    const { hooks, sent } = demanded();
    hooks.untwistPrepareShards?.([VUE.sha256]);
    const late = new ShardDelivery({ shards: async () => [null] }, INDEX);
    late.fill(sent[0]!, () => false);
    await settled();
    expect(late.timings()).toEqual([]);
  });
});
