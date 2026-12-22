import { shardOwner, type CollectionIndex, type CollectionShard } from '../libraries/collection-format';
import { blockingWait, createMailbox, receive, type Mailbox, type MailboxWait } from './shard-mailbox';
import { LIBRARY_WAIT_MS } from './time-limit';

const LATE_WAIT_MS = 1_000;

export interface ReaderOptions {
  readonly index: CollectionIndex;
  readonly send: (mailbox: Mailbox) => void;
  readonly now?: () => number;
  readonly wait?: MailboxWait;
  readonly budgetMs?: number;
  readonly lateMs?: number;
}

export class ShardReader {
  readonly #options: ReaderOptions;
  readonly #mailboxes = new Map<string, Mailbox>();
  readonly #waits = new Map<Mailbox, number>();
  readonly #unread = new Set<string>();
  readonly #loaded: string[] = [];
  readonly #failed: string[] = [];
  #waitedMs = 0;

  constructor(options: ReaderOptions) {
    this.#options = options;
  }

  prepare(hashes: readonly string[]): void {
    const shards = hashes
      .filter((sha) => !this.#mailboxes.has(sha))
      .map((sha) => shardOwner(this.#options.index, sha)?.shard ?? null)
      .filter((shard): shard is CollectionShard => shard !== null);
    if (shards.length === 0) {
      return;
    }
    const mailbox = createMailbox(shards);
    shards.forEach((shard) => {
      this.#mailboxes.set(shard.sha256, mailbox);
      this.#unread.add(shard.sha256);
    });
    this.#options.send(mailbox);
  }

  read(sha: string): Uint8Array<ArrayBuffer> | undefined {
    const { now = () => performance.now(), wait = blockingWait, budgetMs = LIBRARY_WAIT_MS, lateMs = LATE_WAIT_MS } = this.#options;
    const mailbox = this.#mailboxes.get(sha);
    if (mailbox === undefined) {
      return undefined;
    }
    const started = now();
    const waited = this.#waits.get(mailbox) ?? 0;
    const bytes = receive(mailbox, sha, Math.max(budgetMs - this.#waitedMs, lateMs - waited), wait);
    const spent = now() - started;
    this.#waits.set(mailbox, waited + spent);
    this.#waitedMs += spent;
    this.#unread.delete(sha);
    (bytes === null ? this.#failed : this.#loaded).push(sha);
    return bytes ?? undefined;
  }

  get unread(): number {
    return this.#unread.size;
  }

  get waitedMs(): number {
    return this.#waitedMs;
  }

  get loaded(): readonly string[] {
    return this.#loaded;
  }

  get failed(): readonly string[] {
    return this.#failed;
  }
}
