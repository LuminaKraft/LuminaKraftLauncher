import { describe, it, expect, beforeEach, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('@tauri-apps/plugin-fs', () => ({ readFile: vi.fn() }));
vi.mock('../supabaseClient', () => ({
  supabase: {
    from: () => {
      throw new Error('network down');
    },
    auth: { getUser: () => Promise.resolve({ data: { user: null } }) },
    rpc: () => Promise.reject(new Error('network down')),
  },
}));

beforeEach(() => {
  localStorage.clear();
  vi.resetModules();
});

const staleCatalog = { modpacks: [{ id: 'old' }], featuredModpacks: [] };

describe('fetchModpacksData stale-while-revalidate', () => {
  it('returns the expired saved catalog immediately when allowStale is set', async () => {
    const hourAgo = Date.now() - 60 * 60 * 1000;
    localStorage.setItem(
      'LK_CACHE:modpacks_data_en',
      JSON.stringify({ data: staleCatalog, timestamp: hourAgo, expiresAt: hourAgo + 1 }),
    );
    const { default: LauncherService } = await import('../launcherService');
    const svc = LauncherService.getInstance();

    expect(svc.hasCachedModpacks()).toBe(true);
    const result = await svc.fetchModpacksData({ allowStale: true });
    expect(result).toEqual(staleCatalog);
  });

  it('reports no cached catalog on a clean install', async () => {
    const { default: LauncherService } = await import('../launcherService');
    expect(LauncherService.getInstance().hasCachedModpacks()).toBe(false);
  });
});
