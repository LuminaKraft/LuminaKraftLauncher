import type { ModpackStatus } from '../types/launcher';

/** Statuses that belong to an action in progress or to a running game: only that action ends them */
const IN_PROGRESS: ReadonlySet<ModpackStatus> = new Set<ModpackStatus>([
  'installing',
  'updating',
  'repairing',
  'reinstalling',
  'launching',
  'running',
  'stopping',
  'removing',
]);

/**
 * Whether a refresh may replace a card's status with the one read from disk. The disk
 * knows nothing about what is happening right now: a catalog refresh used to turn a
 * running game or a half-done install back into "installed".
 */
export const shouldApplyDiskState = (current: ModpackStatus | undefined): boolean =>
  current === undefined || !IN_PROGRESS.has(current);
