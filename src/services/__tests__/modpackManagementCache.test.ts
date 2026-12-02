import { describe, it, expect, vi } from 'vitest';

vi.mock('../supabaseClient', () => ({
  supabase: { auth: { onAuthStateChange: vi.fn() } },
  supabaseUrl: 'http://localhost',
}));

import { ModpackManagementService } from '../modpackManagementService';

describe('ModpackManagementService.invalidateUserModpacks', () => {
  it('drops the modpack list but keeps cached permissions', () => {
    const service = ModpackManagementService.getInstance() as any;
    const future = Date.now() + 60_000;
    service.cache.set('user_modpacks', { data: [{ id: 'a' }], timestamp: Date.now(), expiresAt: future });
    service.cache.set('can_manage', { data: true, timestamp: Date.now(), expiresAt: future });

    service.invalidateUserModpacks();

    expect(service.cache.has('user_modpacks')).toBe(false);
    expect(service.cache.has('can_manage')).toBe(true);
  });
});
