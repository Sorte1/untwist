import type { EditorView } from '@codemirror/view';
import { byId } from '../../dom';
import type { LibraryClient } from '../../libraries/lazy';
import type { AppState } from '../../state';
import type { Store } from '../../store';

export function mountLibrariesWhenUsed(store: Store<AppState>, output: EditorView, collection: LibraryClient, run: () => void): void {
  const tab = byId<HTMLButtonElement>('libraries-tab');
  const start = (open: boolean) => {
    stop();
    tab.removeEventListener('click', clicked);
    import('../libraries-tab').then(
      (module) => module.mountLibrariesTab(store, output, collection, run, open),
      () => mountLibrariesWhenUsed(store, output, collection, run),
    );
  };
  const clicked = () => start(true);
  const stop = store.subscribe((state, previous) => {
    if (state.run.result !== previous.run.result && state.run.result !== null) {
      start(false);
    }
  });
  tab.addEventListener('click', clicked);
}
