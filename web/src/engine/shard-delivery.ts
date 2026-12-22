import { shardOwner, type CollectionIndex } from '../libraries/collection-format';
import type { FetchedShard } from '../libraries/collection';
import type { LibraryClient } from '../libraries/lazy';
import { deliver, type Mailbox, type MailboxShard } from './shard-mailbox';
import { timingAfter } from './table-timing';
import type { TableTiming } from './types';

export class ShardDelivery {
  readonly #client: Pick<LibraryClient, 'shards'>;
  readonly #index: CollectionIndex;
  readonly #timings = new Map<string, TableTiming>();

  constructor(client: Pick<LibraryClient, 'shards'>, index: CollectionIndex) {
    this.#client = client;
    this.#index = index;
  }

  fill(mailbox: Mailbox, wanted: () => boolean): void {
    mailbox.shards.forEach((entry) => {
      const answer = (content: FetchedShard | null) => {
        if (wanted()) {
          this.#record(entry, content);
          deliver(mailbox, entry, content);
        }
      };
      this.#client.shards([entry.shard]).then(([content]) => answer(content ?? null), () => answer(null));
    });
  }

  timings(): TableTiming[] {
    return [...this.#timings.values()];
  }

  #record({ shard }: MailboxShard, content: FetchedShard | null): void {
    const owner = shardOwner(this.#index, shard.sha256);
    if (owner !== null) {
      this.#timings.set(owner.pkg.id, timingAfter(this.#timings.get(owner.pkg.id), owner, content));
    }
  }
}
