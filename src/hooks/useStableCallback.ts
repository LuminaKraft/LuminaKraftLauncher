import { useCallback, useLayoutEffect, useRef } from 'react';

/**
 * A function with a fixed identity that always calls the latest `fn` of the last render.
 * Lets a memoized child receive a callback that closes over fresh state without the child
 * re-rendering every time the parent does.
 */
export function useStableCallback<Args extends unknown[], Result>(
  fn: (..._args: Args) => Result,
): (..._args: Args) => Result {
  const ref = useRef(fn);
  useLayoutEffect(() => {
    ref.current = fn;
  });
  return useCallback((...args: Args) => ref.current(...args), []);
}
