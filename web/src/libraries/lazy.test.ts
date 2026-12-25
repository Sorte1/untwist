import { describe, expect, it, vi } from 'vitest';

const created = vi.hoisted(() => ({ count: 0 }));

vi.mock('./collection', () => ({
  LibraryCollection: class {
    constructor() {
      created.count += 1;
    }
    files = () => Promise.resolve(null);
    index = () => Promise.resolve(null);
    delivery = (index: unknown) => ({ index });
    shards = (shards: readonly unknown[]) => Promise.resolve(shards.map(() => null));
  },
}));

import type { CollectionIndex } from './collection-format';
import { lazyLibraryCollection } from './lazy';

describe('the lazy library collection', () => {
  it('loads the collection client only on its first use and keeps one', async () => {
    const client = lazyLibraryCollection();
    expect(created.count).toBe(0);
    expect(await client.index()).toBeNull();
    expect(await client.files()).toBeNull();
    expect(await client.shards([])).toEqual([]);
    expect(created.count).toBe(1);
  });

  it('starts a new shard delivery for every attempt', async () => {
    const index = { version: 'v', packages: [] } as unknown as CollectionIndex;
    const start = await lazyLibraryCollection().deliveries(index);
    expect(start()).toEqual({ index });
    expect(start()).not.toBe(start());
  });
});
