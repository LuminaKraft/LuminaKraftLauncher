import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { createProgressThrottle } from '../progressThrottle';

type P = { percentage: number; step?: string };

describe('createProgressThrottle', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    vi.setSystemTime(0);
  });
  afterEach(() => {
    vi.useRealTimers();
  });

  it('sends at most ~4 updates per second while keeping the latest value', () => {
    const emit = vi.fn();
    const throttle = createProgressThrottle<P>(emit);
    // 1000 updates in 1 s, same step
    for (let i = 0; i < 1000; i++) {
      throttle.push({ percentage: 10 + i * 0.05, step: 'downloading_mods' });
      vi.advanceTimersByTime(1);
    }
    vi.advanceTimersByTime(250);
    expect(emit.mock.calls.length).toBeLessThanOrEqual(5);
    expect(emit.mock.calls[emit.mock.calls.length - 1][0].percentage).toBeCloseTo(10 + 999 * 0.05);
  });

  it('sends the first update, a new step and 100 % immediately', () => {
    const emit = vi.fn();
    const throttle = createProgressThrottle<P>(emit);
    throttle.push({ percentage: 1, step: 'a' });
    throttle.push({ percentage: 2, step: 'b' });
    throttle.push({ percentage: 100, step: 'b' });
    expect(emit.mock.calls.map(([p]) => p.percentage)).toEqual([1, 2, 100]);
  });

  it('sends the pending value at the end of the interval', () => {
    const emit = vi.fn();
    const throttle = createProgressThrottle<P>(emit);
    throttle.push({ percentage: 1, step: 'a' });
    throttle.push({ percentage: 5, step: 'a' });
    throttle.push({ percentage: 7, step: 'a' });
    expect(emit).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(250);
    expect(emit).toHaveBeenCalledTimes(2);
    expect(emit.mock.calls[1][0].percentage).toBe(7);
  });

  it('drops the pending value after cancel or once the action is no longer active', () => {
    const emit = vi.fn();
    let active = true;
    const throttle = createProgressThrottle<P>(emit, { isActive: () => active });
    throttle.push({ percentage: 1, step: 'a' });
    throttle.push({ percentage: 2, step: 'a' });
    throttle.cancel();
    vi.advanceTimersByTime(500);
    expect(emit).toHaveBeenCalledTimes(1);

    vi.advanceTimersByTime(500);
    throttle.push({ percentage: 3, step: 'a' });
    throttle.push({ percentage: 4, step: 'a' });
    active = false;
    vi.advanceTimersByTime(500);
    expect(emit.mock.calls.map(([p]) => p.percentage)).toEqual([1, 3]);
  });
});
