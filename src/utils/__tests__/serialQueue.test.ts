import { describe, it, expect } from 'vitest';
import { createSerialQueue } from '../serialQueue';

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((r) => { resolve = r; });
  return { promise, resolve };
}

describe('createSerialQueue', () => {
  it('runs tasks of the same key one after another, in order', async () => {
    const queue = createSerialQueue();
    const log: string[] = [];
    const first = deferred();

    const a = queue.run('k', async () => { log.push('a start'); await first.promise; log.push('a end'); });
    const b = queue.run('k', async () => { log.push('b start'); });
    await Promise.resolve();
    expect(log).toEqual(['a start']); // b waits for a

    first.resolve();
    await Promise.all([a, b]);
    expect(log).toEqual(['a start', 'a end', 'b start']);
  });

  it('does not make different keys wait for each other', async () => {
    const queue = createSerialQueue();
    const block = deferred();
    const log: string[] = [];

    void queue.run('one', async () => { await block.promise; });
    await queue.run('two', async () => { log.push('two ran'); });
    expect(log).toEqual(['two ran']);
    block.resolve();
  });

  it('tells only the last waiting task that it is the last', async () => {
    const queue = createSerialQueue();
    const seen: boolean[] = [];

    const tasks = [1, 2, 3].map(() => queue.run('k', async (isLast) => { seen.push(isLast()); }));
    await Promise.all(tasks);
    expect(seen).toEqual([false, false, true]);

    // Once drained, a new task is alone again
    await queue.run('k', async (isLast) => { seen.push(isLast()); });
    expect(seen[3]).toBe(true);
  });

  it('keeps going after a task fails and still reports the failure to its caller', async () => {
    const queue = createSerialQueue();
    const failing = queue.run('k', async () => { throw new Error('boom'); });
    const next = queue.run('k', async () => 'ok');

    await expect(failing).rejects.toThrow('boom');
    await expect(next).resolves.toBe('ok');
  });
});
