/**
 * Microsoft tokens go to the OS credential store, not to localStorage.
 * The Tauri commands are faked with an in-memory map.
 */
import { describe, it, expect, beforeEach, vi } from 'vitest';

const store = new Map<string, string>();
let storeWorks = true;

vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (cmd: string, args: { key: string; value?: string }) => {
    if (!storeWorks) throw new Error('SECURE_STORE_UNSUPPORTED');
    if (cmd === 'secure_store_set') { store.set(args.key, args.value!); return null; }
    if (cmd === 'secure_store_get') return store.get(args.key) ?? null;
    if (cmd === 'secure_store_delete') { store.delete(args.key); return null; }
    return null;
  }),
}));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));
vi.mock('@tauri-apps/plugin-fs', () => ({ readFile: vi.fn() }));
vi.mock('../supabaseClient', () => ({ supabase: {} }));
vi.mock('../authService', () => ({ default: { getInstance: () => ({}) } }));

const account = {
  xuid: 'x', exp: 1, uuid: 'u', username: 'Steve',
  accessToken: 'ACCESS-SECRET', refreshToken: 'REFRESH-SECRET', clientId: 'c',
};

const flush = () => new Promise(resolve => setTimeout(resolve, 0));
const savedRaw = () => localStorage.getItem('LuminaKraftLauncher_settings') ?? '';

beforeEach(() => {
  localStorage.clear();
  store.clear();
  storeWorks = true;
  (window as any).__TAURI_INTERNALS__ = {};
  vi.resetModules();
});

describe('Microsoft tokens and the credential store', () => {
  it('keeps the tokens out of localStorage and reads them back on start', async () => {
    const { default: LauncherService } = await import('../launcherService');
    LauncherService.getInstance().saveUserSettings({ authMethod: 'microsoft', microsoftAccount: account });
    await flush();

    expect(savedRaw()).not.toContain('REFRESH-SECRET');
    expect(savedRaw()).not.toContain('ACCESS-SECRET');
    expect(store.get('microsoft_account')).toContain('REFRESH-SECRET');

    // Next launch
    vi.resetModules();
    const { default: Fresh } = await import('../launcherService');
    const svc = Fresh.getInstance();
    await svc.loadSecureSettings();
    expect(svc.getUserSettings().microsoftAccount?.refreshToken).toBe('REFRESH-SECRET');
    expect(svc.getUserSettings().microsoftAccount?.username).toBe('Steve');
  });

  it('moves tokens saved by older versions into the credential store', async () => {
    localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify({ authMethod: 'microsoft', microsoftAccount: account }));
    const { default: LauncherService } = await import('../launcherService');
    await LauncherService.getInstance().loadSecureSettings();
    await flush();
    expect(savedRaw()).not.toContain('REFRESH-SECRET');
    expect(store.get('microsoft_account')).toContain('REFRESH-SECRET');
  });

  it('falls back to localStorage when there is no credential store (Linux)', async () => {
    storeWorks = false;
    const { default: LauncherService } = await import('../launcherService');
    LauncherService.getInstance().saveUserSettings({ authMethod: 'microsoft', microsoftAccount: account });
    await flush();
    expect(savedRaw()).toContain('REFRESH-SECRET');
  });

  it('removes the stored tokens when signing out of Microsoft', async () => {
    const { default: LauncherService } = await import('../launcherService');
    const svc = LauncherService.getInstance();
    svc.saveUserSettings({ authMethod: 'microsoft', microsoftAccount: account });
    await flush();
    svc.saveUserSettings({ authMethod: 'offline', microsoftAccount: undefined });
    await flush();
    expect(store.has('microsoft_account')).toBe(false);
  });
});
