/** Minimal shape the throttle looks at; the rest of the progress object is passed through. */
export interface ThrottledProgress {
  percentage: number;
  step?: string;
}

export interface ProgressThrottleOptions {
  /** At most one update per this many ms (default 250) */
  intervalMs?: number;
  /** Checked before a delayed update: false once the action has finished */
  isActive?: () => boolean;
}

export interface ProgressThrottle<T> {
  push: (_progress: T) => void;
  /** Drops a delayed update that has not been sent yet */
  cancel: () => void;
}

/**
 * Limits install progress updates (each one re-renders every LauncherContext consumer).
 * - The first update, a new step and 100 % always go through at once.
 * - Otherwise at most one per `intervalMs`; the latest value is sent at the end of the
 *   interval, so the bar never stays on an old value.
 * 250 ms keeps the ETA working: it needs > 2 s between its 10 latest points.
 */
export function createProgressThrottle<T extends ThrottledProgress>(
  emit: (_progress: T) => void,
  { intervalMs = 250, isActive = () => true }: ProgressThrottleOptions = {},
): ProgressThrottle<T> {
  let lastEmit = -Infinity;
  let lastStep: string | undefined;
  let pending: T | null = null;
  let timer: ReturnType<typeof setTimeout> | null = null;

  const send = (progress: T) => {
    lastEmit = Date.now();
    lastStep = progress.step;
    pending = null;
    emit(progress);
  };

  const clearTimer = () => {
    if (timer !== null) {
      clearTimeout(timer);
      timer = null;
    }
  };

  const push = (progress: T) => {
    const urgent = progress.step !== lastStep || progress.percentage >= 100;
    const elapsed = Date.now() - lastEmit;
    if (urgent || elapsed >= intervalMs) {
      clearTimer();
      send(progress);
      return;
    }
    pending = progress;
    if (timer === null) {
      timer = setTimeout(() => {
        timer = null;
        if (pending && isActive()) send(pending);
        pending = null;
      }, intervalMs - elapsed);
    }
  };

  const cancel = () => {
    clearTimer();
    pending = null;
  };

  return { push, cancel };
}
