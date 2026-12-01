import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { renderHook, act } from '@testing-library/react';
import { useBatchedLogs, appendCapped } from '../useBatchedLogs';

describe('appendCapped', () => {
  it('appends and keeps only the last `max` lines', () => {
    expect(appendCapped(['a', 'b'], ['c'], 5)).toEqual(['a', 'b', 'c']);
    expect(appendCapped(['a', 'b', 'c'], ['d', 'e'], 3)).toEqual(['c', 'd', 'e']);
  });

  it('returns the same array when nothing is added', () => {
    const prev = ['a'];
    expect(appendCapped(prev, [], 3)).toBe(prev);
  });
});

describe('useBatchedLogs', () => {
  beforeEach(() => {
    vi.useFakeTimers();
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  function setup(max = 500, intervalMs = 250) {
    let renders = 0;
    const hook = renderHook(() => {
      renders += 1;
      return useBatchedLogs(max, intervalMs);
    });
    return { ...hook, renders: () => renders };
  }

  it('does not update state until the interval elapses', () => {
    const { result } = setup();
    act(() => {
      result.current.push('line 1');
      result.current.push('line 2');
    });
    expect(result.current.logs).toEqual([]);

    act(() => {
      vi.advanceTimersByTime(250);
    });
    expect(result.current.logs).toEqual(['line 1', 'line 2']);
  });

  it('1000 lines pushed over 1 s produce at most 4 state updates', () => {
    const { result, renders } = setup();
    const initialRenders = renders();

    // 1000 lines spread evenly over 1000 ms (one per ms)
    for (let i = 0; i < 1000; i++) {
      act(() => {
        result.current.push(`line ${i}`);
        vi.advanceTimersByTime(1);
      });
    }
    act(() => {
      vi.advanceTimersByTime(250);
    });

    // Acceptance criterion (design §6.3): 1000 ms / 250 ms => at most 4 state updates
    const updates = renders() - initialRenders;
    expect(updates).toBeGreaterThan(0);
    expect(updates).toBeLessThanOrEqual(4);
    expect(result.current.logs).toHaveLength(500);
    expect(result.current.logs[499]).toBe('line 999');
  });

  it('commits a burst of 1000 lines inside one interval as a single update', () => {
    const { result, renders } = setup();
    const initialRenders = renders();
    act(() => {
      for (let i = 0; i < 1000; i++) result.current.push(`line ${i}`);
    });
    act(() => {
      vi.advanceTimersByTime(250);
    });
    expect(renders() - initialRenders).toBe(1);
    expect(result.current.logs).toHaveLength(500);
    expect(result.current.logs[0]).toBe('line 500');
    expect(result.current.logs[499]).toBe('line 999');
  });

  it('respects the 500 line limit across several flushes', () => {
    const { result } = setup();
    for (let batch = 0; batch < 3; batch++) {
      act(() => {
        for (let i = 0; i < 300; i++) result.current.push(`b${batch}-${i}`);
        vi.advanceTimersByTime(250);
      });
    }
    expect(result.current.logs).toHaveLength(500);
    expect(result.current.logs[499]).toBe('b2-299');
    expect(result.current.logs[0]).toBe('b1-100');
  });

  it('clear empties the logs and drops pending lines', () => {
    const { result } = setup();
    act(() => {
      result.current.push('old');
      vi.advanceTimersByTime(250);
    });
    expect(result.current.logs).toEqual(['old']);

    act(() => {
      result.current.push('pending');
      result.current.clear();
    });
    expect(result.current.logs).toEqual([]);

    act(() => {
      vi.advanceTimersByTime(1000);
    });
    expect(result.current.logs).toEqual([]);
  });

  it('keeps no timer running while idle', () => {
    const { result } = setup();
    expect(vi.getTimerCount()).toBe(0);
    act(() => {
      result.current.push('x');
    });
    expect(vi.getTimerCount()).toBe(1);
    act(() => {
      vi.advanceTimersByTime(250);
    });
    expect(vi.getTimerCount()).toBe(0);
  });

  it('clears the pending timer on unmount', () => {
    const { result, unmount } = setup();
    act(() => {
      result.current.push('x');
    });
    expect(vi.getTimerCount()).toBe(1);
    unmount();
    expect(vi.getTimerCount()).toBe(0);
  });

  it('keeps push and clear stable between renders', () => {
    const { result } = setup();
    const { push, clear } = result.current;
    act(() => {
      push('x');
      vi.advanceTimersByTime(250);
    });
    expect(result.current.push).toBe(push);
    expect(result.current.clear).toBe(clear);
  });
});
