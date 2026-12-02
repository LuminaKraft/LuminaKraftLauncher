import { act, renderHook } from '@testing-library/react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useRemoteImage } from './useRemoteImage';

describe('useRemoteImage', () => {
  let reachable = false;

  beforeEach(() => {
    vi.useFakeTimers();
    reachable = false;
    vi.stubGlobal('Image', class {
      onload: () => void = () => {};
      onerror: () => void = () => {};
      set src(_url: string) {
        queueMicrotask(() => (reachable ? this.onload() : this.onerror()));
      }
    });
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    vi.useRealTimers();
  });

  it('shows a failed image once a later attempt reaches it', async () => {
    const url = 'https://example.test/retry.png';
    const { result } = renderHook(() => useRemoteImage(url));
    await act(() => vi.advanceTimersByTimeAsync(0));
    expect(result.current).toBeUndefined();

    reachable = true;
    await act(() => vi.advanceTimersByTimeAsync(5_000));
    expect(result.current).toBe(url);
  });

  it('retries at once when the connection comes back', async () => {
    const url = 'https://example.test/online.png';
    const { result } = renderHook(() => useRemoteImage(url));
    await act(() => vi.advanceTimersByTimeAsync(0));

    reachable = true;
    await act(async () => {
      window.dispatchEvent(new Event('online'));
      await vi.advanceTimersByTimeAsync(0);
    });
    expect(result.current).toBe(url);
  });

  it('passes local sources through', () => {
    expect(renderHook(() => useRemoteImage('data:image/png;base64,AA==')).result.current).toBe('data:image/png;base64,AA==');
  });
});
