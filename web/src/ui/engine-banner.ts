import { byId } from '../dom';
import type { AppState } from '../state';
import type { Store } from '../store';

export function mountEngineBanner(store: Store<AppState>, load: () => void): void {
  byId('engine-retry').addEventListener('click', load);
  store.subscribe(({ engine }) => {
    byId('engine-banner').hidden = engine !== 'failed';
  });
}
