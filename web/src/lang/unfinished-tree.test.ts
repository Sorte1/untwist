import { CompletionContext } from '@codemirror/autocomplete';
import { javascriptLanguage } from '@codemirror/lang-javascript';
import { LanguageSupport, syntaxTree } from '@codemirror/language';
import { EditorState, type Transaction, type TransactionSpec } from '@codemirror/state';
import type { EditorView } from '@codemirror/view';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { LangClient } from './client';
import { completionSource } from './complete';
import { PARSE_GIVE_UP_MS, PARSE_PAUSE_MS, whenParsed } from './when-parsed';

const DOC = 'const box = { width: 1 };\nbox.';
const LONG = `${'value = [1, 2, 3];\n'.repeat(5000)}box.`;
const SLOW_STEP_MS = 30;

function slowly<T>(work: () => T): T {
  const start = performance.now();
  let steps = 0;
  const clock = vi.spyOn(Date, 'now').mockImplementation(() => start + (steps += SLOW_STEP_MS));
  try {
    return work();
  } finally {
    clock.mockRestore();
  }
}

function openedSlowly(doc: string, head = doc.length): EditorState {
  return slowly(() => EditorState.create({ doc, selection: { anchor: head }, extensions: [new LanguageSupport(javascriptLanguage)] }));
}

function viewOf(state: EditorState) {
  const view = {
    state,
    viewport: { from: 0, to: state.doc.length },
    dispatch(...specs: (Transaction | readonly Transaction[] | TransactionSpec)[]) {
      view.state = view.state.update(...(specs as TransactionSpec[])).state;
    },
  };
  return view;
}

function clientWith(properties: readonly string[]): LangClient {
  const replies: Readonly<Record<string, unknown>> = { completions: [{ label: 'box', kind: 'const' }], describe: { kind: 'const', form: 'object', properties } };
  return { query: (op: string) => Promise.resolve(JSON.stringify(replies[op])) } as unknown as LangClient;
}

function complete(view: ReturnType<typeof viewOf>) {
  const context = new CompletionContext(view.state, view.state.selection.main.head, false, view as unknown as EditorView);
  return completionSource(clientWith(['width']))(context);
}

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('completions over an unfinished tree', () => {
  it('list the members once the parse reaches the cursor', async () => {
    const view = viewOf(openedSlowly(DOC));
    expect(syntaxTree(view.state).length).toBeLessThan(DOC.length);
    const result = await complete(view);
    expect(result?.options.map((option) => option.label)).toContain('width');
  });

  it('stay empty inside a string', async () => {
    const doc = 'const text = "box.";';
    expect(await complete(viewOf(openedSlowly(doc, doc.length - 2)))).toBeNull();
  });

  it('answer plain words at once', () => {
    const view = viewOf(openedSlowly('const box = 1;\nbo'));
    const dispatch = vi.spyOn(view, 'dispatch');
    const result = complete(view);
    expect(dispatch).not.toHaveBeenCalled();
    return expect(result).resolves.not.toBeNull();
  });
});

describe('waiting for the parse', () => {
  function barelyMoving(): void {
    let now = 0;
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'performance'] });
    vi.spyOn(Date, 'now').mockImplementation(() => (now += SLOW_STEP_MS));
  }

  it('leaves the finished tree in the view', async () => {
    const view = viewOf(openedSlowly(DOC));
    expect(await whenParsed(view, DOC.length)).toBe(true);
    expect(syntaxTree(view.state).length).toBe(DOC.length);
  });

  it('does nothing to a view that is already parsed', async () => {
    const view = viewOf(openedSlowly(DOC));
    await whenParsed(view, DOC.length);
    const dispatch = vi.spyOn(view, 'dispatch');
    expect(await whenParsed(view, DOC.length)).toBe(true);
    expect(dispatch).not.toHaveBeenCalled();
  });

  it('gives up after a fixed time', async () => {
    barelyMoving();
    const answer = whenParsed(viewOf(EditorState.create({ doc: DOC })), DOC.length);
    await vi.advanceTimersByTimeAsync(PARSE_GIVE_UP_MS - PARSE_PAUSE_MS);
    expect(vi.getTimerCount()).toBe(1);
    await vi.advanceTimersByTimeAsync(2 * PARSE_PAUSE_MS);
    expect(await answer).toBe(false);
    expect(vi.getTimerCount()).toBe(0);
  });

  it('drops the answer when the text changes', async () => {
    barelyMoving();
    const view = viewOf(openedSlowly(LONG));
    const answer = whenParsed(view, LONG.length);
    view.dispatch({ changes: { from: 0, insert: ' ' } });
    await vi.advanceTimersByTimeAsync(PARSE_PAUSE_MS);
    expect(await answer).toBe(false);
  });

  it('drops the answer when it is no longer wanted', async () => {
    barelyMoving();
    const view = viewOf(openedSlowly(LONG));
    const answer = whenParsed(view, LONG.length, () => view.state.selection.main.head === LONG.length);
    view.dispatch({ selection: { anchor: 0 } });
    await vi.advanceTimersByTimeAsync(PARSE_PAUSE_MS);
    expect(await answer).toBe(false);
  });
});
