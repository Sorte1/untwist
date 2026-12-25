import { byId, setText } from '../dom';
import type { RunResult } from '../engine/types';
import { missingLibraries, missingNotice, RERUN_TEXT } from '../missing-libraries';
import type { AppState, InputState } from '../state';
import { NO_STEPS, type StepsState } from '../steps';
import type { Store } from '../store';

function redo(store: Store<AppState>, compared: RunResult | null, steps: StepsState): void {
  if (missingLibraries(steps) !== null) {
    store.update((state) => ({ ...state, steps: NO_STEPS }));
  }
  if (missingLibraries(compared) !== null) {
    byId('compare-modes').click();
  }
}

export function mountLibrariesBanner(store: Store<AppState>, start: (input: InputState, flags: string) => void): void {
  const banner = byId('libraries-banner');
  const button = byId<HTMLButtonElement>('libraries-rerun');
  setText(byId('libraries-banner-detail'), RERUN_TEXT);
  button.addEventListener('click', () => {
    const { run, compare, steps } = store.get();
    if (missingLibraries(run.result) === null) {
      redo(store, compare.result, steps);
    } else if (run.outputInput !== null && run.outputFlags !== null) {
      start(run.outputInput, run.outputFlags);
    }
  });
  store.subscribe(({ run, compare, steps, engine }) => {
    const current = run.result;
    const notice = missingNotice({
      run: current,
      compare: compare.base === current ? compare.result : null,
      steps: steps.base === current ? steps : null,
    });
    banner.hidden = notice === null;
    setText(byId('libraries-banner-text'), notice ?? '');
    button.disabled = engine !== 'ready' || run.status === 'running';
  });
}
