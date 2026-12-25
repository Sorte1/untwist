import { byId, setText } from '../dom';
import { flagsFrom } from '../settings/flags';
import type { AppState, InputState } from '../state';
import type { Store } from '../store';

const SPLIT_TEXT = "This bundle can be split with 'Assume ES modules'.";

export function mountSplitBanner(store: Store<AppState>, start: (input: InputState, flags: string) => void): void {
  const banner = byId('split-banner');
  const button = byId<HTMLButtonElement>('split-assume');
  setText(byId('split-banner-text'), SPLIT_TEXT);
  button.addEventListener('click', () => {
    const { run } = store.get();
    if (run.outputInput === null) {
      return;
    }
    store.update((state) => ({ ...state, settings: { ...state.settings, split: true, assume: true } }));
    start(run.outputInput, flagsFrom(store.get().settings));
  });
  store.subscribe((state) => {
    const { run } = state;
    banner.hidden = !run.assumedSplit;
    button.disabled = state.engine !== 'ready' || run.status === 'running';
  });
}
