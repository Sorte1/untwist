import { describe, expect, it, vi } from 'vitest';
import { DotlessAnalysis, withoutDot } from './dotless';

const TEXT = 'const box = { width: 1 };\nbox.';
const FROM = TEXT.lastIndexOf('box');

function analyser() {
  const free = vi.fn();
  const analyze = vi.fn((text: string) => ({ text, free, problems_json: () => (/\.\s*$|let = ;/.test(text) ? '["unexpected"]' : '[]') }));
  return { analyze, free };
}

describe('a text without its unfinished dot', () => {
  it('keeps every other position', () => {
    expect(withoutDot(TEXT, FROM, 'box')).toBe('const box = { width: 1 };\nbox ');
    expect(withoutDot('é = 1; box?.', 7, 'box')).toBe('é = 1; box  ');
    expect(withoutDot('box\n  .', 0, 'box')).toBe('box\n   ');
  });

  it('does not exist when no dot follows the name', () => {
    expect(withoutDot('box', 0, 'box')).toBeNull();
    expect(withoutDot('box(', 0, 'box')).toBeNull();
    expect(withoutDot('boxes.', 0, 'box')).toBeNull();
    expect(withoutDot('box...', 0, 'box')).toBeNull();
  });
});

describe('the analysis of that text', () => {
  it('is made once, on the first question', () => {
    const { analyze } = analyser();
    const dotless = new DotlessAnalysis(analyze);
    dotless.follow(TEXT);
    expect(analyze).not.toHaveBeenCalled();
    const first = dotless.at(FROM, 'box');
    expect(first?.text).toBe('const box = { width: 1 };\nbox ');
    expect(dotless.at(FROM, 'box')).toBe(first);
    expect(analyze).toHaveBeenCalledTimes(1);
  });

  it('is refused and not retried when the text has another error', () => {
    const { analyze, free } = analyser();
    const dotless = new DotlessAnalysis(analyze);
    dotless.follow(`let = ;\n${TEXT}`);
    expect(dotless.at(FROM + 8, 'box')).toBeNull();
    expect(dotless.at(FROM + 8, 'box')).toBeNull();
    expect(analyze).toHaveBeenCalledTimes(1);
    expect(free).toHaveBeenCalledTimes(1);
  });

  it('is dropped when the text changes or a clean version exists', () => {
    const { analyze, free } = analyser();
    const dotless = new DotlessAnalysis(analyze);
    dotless.follow(TEXT);
    dotless.at(FROM, 'box');
    dotless.follow(null);
    expect(free).toHaveBeenCalledTimes(1);
    expect(dotless.at(FROM, 'box')).toBeNull();
    expect(analyze).toHaveBeenCalledTimes(1);
  });
});
