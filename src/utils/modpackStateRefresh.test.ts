import { describe, expect, it } from 'vitest';
import { shouldApplyDiskState } from './modpackStateRefresh';

describe('shouldApplyDiskState', () => {
  it('leaves actions in progress and running games alone', () => {
    for (const status of ['installing', 'updating', 'repairing', 'reinstalling', 'launching', 'running', 'stopping', 'removing'] as const) {
      expect(shouldApplyDiskState(status), status).toBe(false);
    }
  });

  it('refreshes cards that are at rest, such as after a failed reimport', () => {
    for (const status of [undefined, 'not_installed', 'installed', 'outdated', 'error'] as const) {
      expect(shouldApplyDiskState(status), String(status)).toBe(true);
    }
  });
});
