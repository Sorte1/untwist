import type { LibraryCollection } from './collection';

export type LibraryClient = Pick<LibraryCollection, 'files' | 'index' | 'shards'>;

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
  };
}
