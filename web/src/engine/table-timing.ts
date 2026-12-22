import type { FetchedShard } from '../libraries/collection';
import type { CollectionPackage, CollectionShard } from '../libraries/collection-format';
import type { TableTiming } from './types';

export interface OwnedShard {
  readonly pkg: CollectionPackage;
  readonly shard: CollectionShard;
}

export function timingAfter(previous: TableTiming | undefined, { pkg, shard }: OwnedShard, content: FetchedShard | null): TableTiming {
  return {
    id: pkg.id,
    bytes: (previous?.bytes ?? 0) + shard.bytes,
    ms: (previous?.ms ?? 0) + (content?.ms ?? 0),
    source: previous?.source ?? content?.source ?? null,
  };
}
