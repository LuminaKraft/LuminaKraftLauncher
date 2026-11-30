/**
 * What the frontend sends to Rust as `UserSettings` (install / launch commands).
 */
import { describe, it, expect, beforeEach, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('@tauri-apps/plugin-fs', () => ({ readFile: vi.fn() }));
vi.mock('../supabaseClient', () => ({
  supabase: {
    from: () => ({
      select: () => ({ limit: () => Promise.resolve({ error: null }) }),
    }),
    auth: { getUser: () => Promise.resolve({ data: { user: null } }) },
    rpc: () => Promise.resolve({ data: null, error: null }),
  },
}));
vi.mock('../authService', () => ({
  default: { getInstance: () => ({ getSupabaseAccessToken: () => Promise.resolve(null) }) },
}));

beforeEach(() => {
  localStorage.clear();
  vi.resetModules();
});

async function transform(settings: Record<string, unknown>) {
  const { default: LauncherService } = await import('../launcherService');
  const svc = LauncherService.getInstance() as any;
  return svc.transformUserSettingsForBackend({ username: 'Steve', allocatedRam: 4096, ...settings });
}

describe('transformUserSettingsForBackend', () => {
  it('keeps enableAnimations = false instead of forcing true', async () => {
    expect((await transform({ enableAnimations: false })).enableAnimations).toBe(false);
    expect((await transform({ enableAnimations: true })).enableAnimations).toBe(true);
    expect((await transform({})).enableAnimations).toBe(true);
  });

  it('sends the download and write limits chosen in Settings', async () => {
    const sent = await transform({ maxConcurrentDownloads: 3, maxConcurrentWrites: 7 });
    expect(sent.maxConcurrentDownloads).toBe(3);
    expect(sent.maxConcurrentWrites).toBe(7);
  });

  it('sends null when the limits were never set, so Rust keeps its default', async () => {
    const sent = await transform({});
    expect(sent.maxConcurrentDownloads).toBeNull();
    expect(sent.maxConcurrentWrites).toBeNull();
  });
});

describe('world backup setting', () => {
  it('is on unless the player turned it off', async () => {
    expect((await transform({})).backupWorldsBeforeUpdate).toBe(true);
    expect((await transform({ backupWorldsBeforeUpdate: true })).backupWorldsBeforeUpdate).toBe(true);
    expect((await transform({ backupWorldsBeforeUpdate: false })).backupWorldsBeforeUpdate).toBe(false);
  });
});
