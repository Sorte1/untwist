import type { LibraryTablesUsed } from './engine/types';

const NAMES_SHOWN = 4;

export const RERUN_TEXT = 'Running again may give a different result.';

type Finished = { readonly libraryTables?: LibraryTablesUsed | undefined } | null;

export interface LibraryRuns {
  readonly run: Finished;
  readonly compare: Finished;
  readonly steps: Finished;
}

function named(ids: readonly string[]): string {
  const more = ids.length - NAMES_SHOWN;
  return more > 0 ? `${ids.slice(0, NAMES_SHOWN).join(', ')} and ${more} more` : ids.join(', ');
}

export function missingLibraries(result: Finished): string | null {
  const used = result?.libraryTables;
  if (used === undefined || (used.failed.length === 0 && used.error === '')) {
    return null;
  }
  return used.failed.length === 0 ? used.error : `not loaded: ${named(used.failed)}`;
}

export function missingNotice({ run, compare, steps }: LibraryRuns): string | null {
  const parts = [
    { subject: 'this run', missing: missingLibraries(run) },
    { subject: 'the comparison', missing: missingLibraries(compare) },
    { subject: 'the recorded steps', missing: missingLibraries(steps) },
  ].filter(({ missing }) => missing !== null);
  return parts.length === 0 ? null : parts.map(({ subject, missing }) => `Library data was missing for ${subject} (${missing ?? ''}).`).join(' ');
}
