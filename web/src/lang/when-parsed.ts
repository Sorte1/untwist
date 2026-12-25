import { ensureSyntaxTree, syntaxTree } from '@codemirror/language';
import type { EditorView } from '@codemirror/view';

export const PARSE_SLICE_MS = 10;
export const PARSE_PAUSE_MS = 40;
export const PARSE_GIVE_UP_MS = 10_000;

export type ParsedView = Pick<EditorView, 'state' | 'viewport' | 'dispatch'>;

const pause = (ms: number): Promise<void> => new Promise((resolve) => setTimeout(resolve, ms));

function parsedTo(view: ParsedView, pos: number): boolean {
  const upto = Math.min(view.state.doc.length, Math.max(pos, view.viewport.to));
  const tree = ensureSyntaxTree(view.state, upto, PARSE_SLICE_MS);
  if (tree === null) {
    return false;
  }
  if (tree !== syntaxTree(view.state)) {
    view.dispatch({});
  }
  return true;
}

export async function whenParsed(view: ParsedView, pos: number, isWanted: () => boolean = () => true): Promise<boolean> {
  const { doc } = view.state;
  const deadline = performance.now() + PARSE_GIVE_UP_MS;
  while (!parsedTo(view, pos)) {
    if (performance.now() >= deadline) {
      return false;
    }
    await pause(PARSE_PAUSE_MS);
    if (view.state.doc !== doc || !isWanted()) {
      return false;
    }
  }
  return true;
}
