import type { Text } from '@codemirror/state';
import type { EditorView } from '@codemirror/view';
import { Engine } from '../engine/engine';
import { withinLimit } from '../engine/time-limit';
import type { RunResult } from '../engine/types';
import { clearNotice, showNotice } from './notice';

export const FORMAT_FLAGS = '--no-unpack --no-deobfuscate --no-jsx --rename none';

const ENGINE_WAIT_MS = 5000;

export type Formatted = { readonly text: string } | { readonly refused: string };

export type Formatter = (view: EditorView) => boolean;

export function formatOutcome(result: Pick<RunResult, 'stdout' | 'stderr' | 'code' | 'trap'>): Formatted {
  if (result.trap !== null) {
    return { refused: 'the engine ran out of stack' };
  }
  if (result.code !== 0) {
    const reason = result.stderr.split('\n').find((line) => line.trim() !== '')?.trim();
    return { refused: reason ?? `the engine exited with ${result.code}` };
  }
  return { text: result.stdout };
}

export function keptLine(doc: Text, head: number, next: Text): number {
  const number = Math.min(doc.lineAt(head).number, next.lines);
  return next.line(number).from;
}

function message(error: unknown): string {
  return error instanceof Error ? error.message : String(error);
}

function apply(view: EditorView, before: Text, outcome: Formatted): void {
  if ('refused' in outcome) {
    showNotice(view, `Not formatted: ${outcome.refused}`, 'error');
    return;
  }
  if (view.state.doc !== before) {
    showNotice(view, 'Not formatted: the text changed while formatting', 'error');
    return;
  }
  if (outcome.text === before.toString()) {
    showNotice(view, 'Already formatted');
    return;
  }
  const head = view.state.selection.main.head;
  const next = view.state.toText(outcome.text);
  view.dispatch({
    changes: { from: 0, to: before.length, insert: next },
    selection: { anchor: keptLine(before, head, next) },
    scrollIntoView: true,
    userEvent: 'format',
    effects: clearNotice(),
  });
}

export function formatter(module: Promise<WebAssembly.Module>): Formatter {
  let engine: Engine | null = null;
  let busy = false;
  const format = async (text: string): Promise<Formatted> => {
    if ((await withinLimit(module, ENGINE_WAIT_MS, null)) === null) {
      return { refused: 'the engine has not loaded' };
    }
    engine ??= new Engine(module, false);
    return formatOutcome(await engine.run(text, FORMAT_FLAGS));
  };
  return (view) => {
    if (view.state.readOnly) {
      showNotice(view, 'Not formatted: this preview is read-only', 'error');
      return true;
    }
    if (busy) {
      return true;
    }
    busy = true;
    const before = view.state.doc;
    showNotice(view, 'Formatting…');
    format(before.toString())
      .then(
        (outcome) => apply(view, before, outcome),
        (error: unknown) => showNotice(view, `Not formatted: ${message(error)}`, 'error'),
      )
      .finally(() => {
        busy = false;
      });
    return true;
  };
}
