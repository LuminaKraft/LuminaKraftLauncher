import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createCoalescer } from '../coalesce';

describe('createCoalescer', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('runs once for a burst and spaces the following run', () => {
    const run = vi.fn();
    const coalescer = createCoalescer(run, 100, 1000);
    coalescer.signal();
    coalescer.signal();
    vi.advanceTimersByTime(100);
    expect(run).toHaveBeenCalledTimes(1);

    coalescer.signal();
    vi.advanceTimersByTime(999);
    expect(run).toHaveBeenCalledTimes(1);
    vi.advanceTimersByTime(1);
    expect(run).toHaveBeenCalledTimes(2);
  });
});
