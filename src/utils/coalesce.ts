/**
 * Turns a burst of signals into one run: `delayMs` after the last signal, and
 * never closer than `minGapMs` to the previous run.
 */
export function createCoalescer(run: () => void, delayMs: number, minGapMs: number) {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let lastRun = -Infinity;

  const cancel = () => {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  };

  return {
    signal(): void {
      cancel();
      const wait = Math.max(delayMs, lastRun + minGapMs - Date.now());
      timer = setTimeout(() => {
        timer = null;
        lastRun = Date.now();
        run();
      }, wait);
    },
    cancel,
  };
}
