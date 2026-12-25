import type { ShardDelivery } from '../engine/shard-delivery';
import type { LibraryCollection } from './collection';
import type { CollectionIndex } from './collection-format';

export type LibraryClient = Pick<LibraryCollection, 'files' | 'index' | 'shards'> & {
  readonly deliveries: (index: CollectionIndex) => Promise<() => ShardDelivery>;
};

export function lazyLibraryCollection(): LibraryClient {
  let loading: Promise<LibraryCollection> | null = null;
  const collection = (): Promise<LibraryCollection> => {
    loading ??= import('./collection').then(
      (module) => new module.LibraryCollection(),
      (error: unknown) => {
        loading = null;
        throw error;
      },
    );
    return loading;
  };
  return {
    files: () => collection().then((client) => client.files()),
    index: () => collection().then((client) => client.index()),
    shards: (shards) => collection().then((client) => client.shards(shards)),
    deliveries: (index) => collection().then((client) => () => client.delivery(index)),
  };
}
