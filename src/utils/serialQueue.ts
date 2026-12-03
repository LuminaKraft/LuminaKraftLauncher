/**
 * Runs tasks that share a key one after another, in the order they were queued.
 *
 * Used by the optimistic switches (hide, show, coming soon, delete): the screen
 * changes at once, but the requests must reach the server in click order, and a
 * failed request has to fall back to what the server really holds. Each task is
 * told whether it is the last one waiting for its key, because only the last one
 * may write the settled state back to the screen; an earlier one would flash a
 * state the user has already moved past.
 */
export function createSerialQueue() {
  const tails = new Map<string, Promise<void>>();
  const waiting = new Map<string, number>();

  return {
    /** True while any task is queued or running */
    isBusy: () => waiting.size > 0,
    run<T>(key: string, task: (_isLast: () => boolean) => Promise<T>): Promise<T> {
      waiting.set(key, (waiting.get(key) ?? 0) + 1);
      const previous = tails.get(key) ?? Promise.resolve();
      const result = previous.then(() => task(() => waiting.get(key) === 1));
      const finished = result
        .catch(() => undefined)
        .then(() => {
          const left = (waiting.get(key) ?? 1) - 1;
          if (left <= 0) {
            waiting.delete(key);
            if (tails.get(key) === finished) tails.delete(key);
          } else {
            waiting.set(key, left);
          }
        });
      tails.set(key, finished);
      return result;
    },
  };
}
