import { describe, it, expect } from 'vitest';
import { shouldRunPeriodicRefresh } from '../periodicRefresh';

describe('shouldRunPeriodicRefresh', () => {
  it.each([
    [0, 'visible', true],
    [0, undefined, true],
    [0, 'hidden', false],
    [1, 'visible', false],
    [2, 'visible', false],
    [1, 'hidden', false],
    [-1, 'visible', true], // defensive: a negative counter means nothing is running
  ] as const)('playing=%s visibility=%s -> %s', (playing, visibility, expected) => {
    expect(shouldRunPeriodicRefresh(playing, visibility)).toBe(expected);
  });
});
