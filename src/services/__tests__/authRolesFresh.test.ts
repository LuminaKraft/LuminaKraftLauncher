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
import { supabase } from '../supabaseClient';

describe('AuthService.ensureRolesFresh', () => {
  it('skips the sync when roles were refreshed recently and syncs when stale', async () => {
    const auth = AuthService.getInstance() as any;
    const sync = vi.spyOn(auth, 'syncDiscordRoles').mockResolvedValue(true);

    vi.mocked(supabase.auth.getSession).mockResolvedValue({ data: { session: { user: { id: 'a' } } } } as any);
    auth.lastRoleSyncAt = Date.now() - 1000;
    auth.lastRoleSyncUserId = 'a';
    await auth.ensureRolesFresh();
    expect(sync).not.toHaveBeenCalled();

    // Another account signed in since: sync again even though it was recent
    auth.lastRoleSyncUserId = 'someone-else';
    await auth.ensureRolesFresh();
    expect(sync).toHaveBeenCalledTimes(1);
    sync.mockClear();

    auth.lastRoleSyncAt = Date.now() - 10 * 60 * 1000;
    await auth.ensureRolesFresh();
    expect(sync).toHaveBeenCalledTimes(1);
  });
});
