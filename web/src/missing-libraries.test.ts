import { describe, expect, it } from 'vitest';
import type { LibraryTablesUsed } from './engine/types';
import { missingLibraries, missingNotice } from './missing-libraries';

const used = (change: Partial<LibraryTablesUsed>) => ({ libraryTables: { collection: 'test', error: '', fetched: ['lodash'], failed: [], reran: false, scanMs: 0, loadMs: 0, ...change } });
const NONE = { run: null, compare: null, steps: null };

describe('the notice about missing library data', () => {
  it('stays away when every table loaded or none was wanted', () => {
    expect(missingLibraries(null)).toBeNull();
    expect(missingLibraries({})).toBeNull();
    expect(missingNotice({ ...NONE, run: used({}), compare: used({}) })).toBeNull();
  });

  it('names the packages that did not load', () => {
    expect(missingNotice({ ...NONE, run: used({ failed: ['core-js'] }) })).toBe('Library data was missing for this run (not loaded: core-js).');
    expect(missingLibraries(used({ failed: ['a', 'b', 'c', 'd', 'e', 'f'] }))).toBe('not loaded: a, b, c, d and 2 more');
  });

  it('gives the reason when the collection itself could not be used', () => {
    expect(missingLibraries(used({ fetched: [], error: 'the library collection could not be read' }))).toBe('the library collection could not be read');
  });

  it('covers a comparison and the recorded steps too', () => {
    expect(missingNotice({ run: used({}), compare: used({ failed: ['vue'] }), steps: used({ failed: ['react'] }) })).toBe(
      'Library data was missing for the comparison (not loaded: vue). Library data was missing for the recorded steps (not loaded: react).',
    );
  });
});
