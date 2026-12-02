import { afterEach, describe, expect, it, vi } from 'vitest';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('../supabaseClient', () => {
  const single = vi.fn().mockResolvedValue({ data: { minecraft_username: 'Steve', email: null } });
  return {
    supabase: {
      auth: {
        onAuthStateChange: vi.fn(() => ({ data: { subscription: { unsubscribe: vi.fn() } } })),
        getSession: vi.fn().mockResolvedValue({ data: { session: { user: { id: 'a' }, provider_token: 't' } } }),
        getUser: vi.fn().mockResolvedValue({ data: { user: { id: 'a' } } }),
        getUserIdentities: vi.fn().mockResolvedValue({ data: { identities: [] } }),
      },
      from: vi.fn(() => ({ select: () => ({ eq: () => ({ single }) }) })),
      functions: { invoke: vi.fn().mockResolvedValue({ data: { success: true }, error: null }) },
    },
    updateUser: vi.fn().mockResolvedValue({ error: null }),
  };
});

import AuthService from '../authService';

const auth = AuthService.getInstance() as any;
let cachedWhenNotified: number[] = [];
const onUpdate = () => cachedWhenNotified.push(auth.cache.size);

describe('AuthService profile-updated', () => {
  afterEach(() => {
    window.removeEventListener('luminakraft:profile-updated', onUpdate);
    cachedWhenNotified = [];
  });

  it.each([
    ['a role sync', () => auth.syncDiscordRoles()],
    ['unlinking Discord', () => auth.unlinkDiscordAccount()],
  ])('is sent with an empty cache after %s', async (_name, action) => {
    window.addEventListener('luminakraft:profile-updated', onUpdate);
    auth.setCache('discord_account', { stale: true }, 60_000);

    await expect(action()).resolves.toBe(true);

    expect(cachedWhenNotified).toEqual([0]);
  });
});
