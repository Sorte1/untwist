import type { AppState } from '../../state';
import type { Store } from '../../store';
import { restoredComponents } from './components';

const hasRestored = (state: AppState): boolean => {
  const restored = restoredComponents(state);
  return restored.files.length + restored.kept.length > 0;
};

export function mountComponentsWhenRestored(store: Store<AppState>, run: () => void): void {
  const stop = store.subscribe((state, previous) => {
    if (state.run.result === previous.run.result || !hasRestored(state)) {
      return;
    }
    stop();
    import('../components-tab').then(
      (module) => module.mountComponentsTab(store, run),
      () => mountComponentsWhenRestored(store, run),
    );
  });
}
