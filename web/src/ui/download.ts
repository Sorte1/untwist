import { byId, setText } from '../dom';
import type { AppState } from '../state';
import type { Store } from '../store';
import { downloadText } from './details/export';
import { restoredComponents } from './components/components';
import { currentBundle } from './module-tree';

const withoutFinalNewline = (text: string): string => (text.endsWith('\n') ? text.slice(0, -1) : text);
const DEOBFUSCATED = 'deobfuscated.js';
const DEOBFUSCATED_TS = 'deobfuscated.ts';

function bundled(state: AppState): boolean {
  return currentBundle(state) !== null && state.run.result?.bundleJson !== null && !state.settings.single;
}

function zipping(state: AppState): boolean {
  return bundled(state) || restoredComponents(state).files.length > 0;
}

export function mountDownload(store: Store<AppState>, shown: () => string): void {
  const button = byId<HTMLButtonElement>('download');
  const note = byId('download-note');
  button.addEventListener('click', () => {
    const state = store.get();
    const result = state.run.result;
    const bundle = currentBundle(state);
    if (result === null) {
      return;
    }
    const index = state.selectedModule;
    const stdout = index === null ? shown() : result.stdout;
    if (!zipping(state)) {
      downloadText(state.settings.types === 'ts' ? DEOBFUSCATED_TS : DEOBFUSCATED, withoutFinalNewline(stdout), 'text/javascript');
      return;
    }
    const codes = index === null ? result.modules : result.modules.map((code, at) => (at === index ? shown() : code));
    const tree = bundled(state) ? bundle : null;
    const components = restoredComponents(state).files;
    import('./zip').then(
      ({ zipPlan, zipBytes }) => {
        const plan = zipPlan(tree === null ? null : result.bundleJson, tree, codes, withoutFinalNewline(stdout), components);
        downloadText('deobfuscated.zip', zipBytes(plan), 'application/zip');
        note.hidden = plan.refused.length === 0;
        setText(note, plan.refused.length === 0 ? '' : `Left out ${plan.refused.length} unsafe path(s): ${plan.refused.join(', ')}`);
      },
      () => {
        note.hidden = false;
        setText(note, 'The zip library failed to load.');
      },
    );
  });
  store.subscribe((state) => {
    button.disabled = state.run.result === null;
    setText(byId('download-label'), zipping(state) ? 'Download .zip' : state.settings.types === 'ts' ? 'Download .ts' : 'Download .js');
  });
}
