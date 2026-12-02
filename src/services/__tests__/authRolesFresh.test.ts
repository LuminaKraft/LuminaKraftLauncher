import { describe, it, expect, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('../supabaseClient', () => ({
  supabase: {
    auth: {
      onAuthStateChange: vi.fn(() => ({ data: { subscription: { unsubscribe: vi.fn() } } })),
      getSession: vi.fn(),
      getUser: vi.fn(),
      signOut: vi.fn(),
      setSession: vi.fn(),
    },
    from: vi.fn(),
    functions: { invoke: vi.fn() },
  },
  updateUser: vi.fn(),
}));

import AuthService from '../authService';

describe('AuthService.ensureRolesFresh', () => {
  it('skips the sync when roles were refreshed recently and syncs when stale', async () => {
    const auth = AuthService.getInstance() as any;
    const sync = vi.spyOn(auth, 'syncDiscordRoles').mockResolvedValue(true);

    auth.lastRoleSyncAt = Date.now() - 1000;
    await auth.ensureRolesFresh();
    expect(sync).not.toHaveBeenCalled();

    auth.lastRoleSyncAt = Date.now() - 10 * 60 * 1000;
    await auth.ensureRolesFresh();
    expect(sync).toHaveBeenCalledTimes(1);
  });
});
