import { useCallback, useEffect, useRef, useState } from 'react';

/** Appends `incoming` to `prev`, keeping only the last `max` lines. Pure. */
export function appendCapped(prev: string[], incoming: string[], max: number): string[] {
  if (incoming.length === 0) return prev;
  const next = prev.concat(incoming);
  return next.length > max ? next.slice(next.length - max) : next;
}

/**
 * Live log buffer that collects lines in a ref and commits them to React state
 * at most once every `intervalMs`, instead of re-rendering on every line.
 * The game can write hundreds of lines per second while loading.
 */
export function useBatchedLogs(max = 500, intervalMs = 250) {
  const [logs, setLogs] = useState<string[]>([]);
  const bufferRef = useRef<string[]>([]);
  const timerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const flush = useCallback(() => {
    timerRef.current = null;
    const pending = bufferRef.current;
    if (pending.length === 0) return;
    bufferRef.current = [];
    setLogs((prev) => appendCapped(prev, pending, max));
  }, [max]);

  const push = useCallback((line: string) => {
    const buffer = bufferRef.current;
    buffer.push(line);
    // Never hold more than `max` pending lines: older ones would be dropped anyway
    if (buffer.length > max) buffer.splice(0, buffer.length - max);
    if (timerRef.current === null) {
      timerRef.current = setTimeout(flush, intervalMs);
    }
  }, [flush, intervalMs, max]);

  const clear = useCallback(() => {
    bufferRef.current = [];
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    setLogs([]);
  }, []);

  useEffect(() => () => {
    if (timerRef.current !== null) {
      clearTimeout(timerRef.current);
      timerRef.current = null;
    }
    bufferRef.current = [];
  }, []);

  return { logs, push, clear };
}
