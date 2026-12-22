import { describe, expect, it } from 'vitest';
import { withinLimit } from './time-limit';

describe('a wait with a limit', () => {
  it('hands over an answer that comes in time', async () => {
    expect(await withinLimit(Promise.resolve('answer'), 1000, 'late')).toBe('answer');
  });

  it('goes on without an answer that never comes', async () => {
    expect(await withinLimit(new Promise<string>(() => undefined), 5, 'late')).toBe('late');
  });

  it('passes a failure on', async () => {
    await expect(withinLimit(Promise.reject(new Error('gone')), 1000, 'late')).rejects.toThrow('gone');
  });
});
