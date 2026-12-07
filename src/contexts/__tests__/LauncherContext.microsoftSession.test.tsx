/**
 * Microsoft session: late answers, sign-out, retries and the credential store (AUD-007, 010, 028).
 * LauncherContext and LauncherService are real; Tauri commands are faked. Fake tokens, no network.
 */
import { act, render, waitFor } from '@testing-library/react';
import { createInstance } from 'i18next';
import { I18nextProvider } from 'react-i18next';
import toast from 'react-hot-toast';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import en from '../../locales/en/common.json';

type Cmd = (_cmd: string, _args?: any) => Promise<unknown>;
const h = vi.hoisted(() => ({ invoke: null as unknown as Cmd, events: new Map<string, (_e: any) => void>() }));
vi.mock('@tauri-apps/api/core', () => ({ invoke: (c: string, a?: any) => h.invoke(c, a) }));
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (n: string, cb: any) => { h.events.set(n, cb); return () => {}; }, emit: vi.fn(),
}));
vi.mock('react-hot-toast', () => ({ default: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }));
vi.mock('../../services/authService', () => {
  const auth = {
    shouldSyncDiscordRoles: async () => false, getDiscordAccount: async () => null,
    getSupabaseAccessToken: async () => null, updateMinecraftUsername: async () => {},
    refreshMicrosoftToken: (refreshToken: string) => h.invoke('refresh_microsoft_token', { refreshToken }),
  };
  return { default: { getInstance: () => auth } };
});
vi.mock('../../services/modpackManagementService', () => ({
  ModpackManagementService: { getInstance: () => ({ setMicrosoftAccount: () => {}, canManageModpacks: async () => ({ canManage: false }) }) },
}));
vi.mock('../../services/supabaseClient', () => ({
  supabase: { auth: { getSession: async () => ({ data: { session: null } }),
    onAuthStateChange: () => ({ data: { subscription: { unsubscribe: () => {} } } }) } },
  getUserProfile: async () => null,
}));
vi.mock('../../services/catalogSync', () => ({ watchCatalog: () => () => {} }));
vi.mock('../../services/discordPresence', () => ({ showMenuPresence: vi.fn(), showPlayingPresence: vi.fn(), clearPresence: vi.fn(), playingNameFor: vi.fn() }));
vi.mock('../../utils/knownErrors', () => ({ initKnownErrors: async () => undefined, matchKnownError: () => null }));
vi.mock('../../components/FailedModsDialog', () => ({ FailedModsDialog: () => null }));

const KEY = 'LuminaKraftLauncher_settings';
const now = () => Math.floor(Date.now() / 1000);
const acc = (tag: string, exp: number) => ({ xuid: 'x', exp, uuid: `uuid-${tag}`, username: tag,
  accessToken: `FAKE-ACCESS-${tag}`, refreshToken: `FAKE-REFRESH-${tag}`, clientId: 'c' });

let store: Map<string, string>;
let refreshes: { token: string; resolve: (_v: any) => void; reject: (_e: any) => void }[];
let setImpl: (_v: string) => Promise<void>;

beforeEach(() => {
  localStorage.clear(); h.events.clear(); vi.resetModules();
  store = new Map(); refreshes = []; setImpl = async v => { store.set('microsoft_account', v); };
  (window as any).__TAURI_INTERNALS__ = {};
  h.invoke = async (cmd, args) => {
    if (cmd === 'refresh_microsoft_token')
      return new Promise((resolve, reject) => refreshes.push({ token: args.refreshToken, resolve, reject }));
    if (cmd === 'secure_store_set') return setImpl(args.value);
    if (cmd === 'secure_store_get') return store.get(args.key) ?? null;
    if (cmd === 'secure_store_delete') { store.delete(args.key); return null; }
    if (cmd === 'get_local_modpacks') return '[]';
    return undefined;
  };
});

let rendered: ReturnType<typeof render>;
afterEach(() => { rendered?.unmount(); vi.useRealTimers(); vi.clearAllMocks(); });

async function boot(account: ReturnType<typeof acc>) {
  localStorage.setItem(KEY, JSON.stringify({ language: 'en', authMethod: 'microsoft', username: account.username,
    discordRichPresence: false, microsoftAccount: account }));
  const { default: Service } = await import('../../services/launcherService');
  const { LauncherProvider, useLauncher } = await import('../LauncherContext');
  const service = Service.getInstance();
  vi.spyOn(service, 'applyAutomaticRamDefault').mockResolvedValue(undefined);
  vi.spyOn(service, 'fetchModpacksData').mockResolvedValue({ modpacks: [] } as any);
  const i18n = createInstance();
  await i18n.init({ lng: 'en', resources: { en: { translation: en } } });
  const ctx = { current: null as any };
  const Probe = () => { ctx.current = useLauncher(); return null; };
  rendered = render(<I18nextProvider i18n={i18n}><LauncherProvider><Probe /></LauncherProvider></I18nextProvider>);
  return { service, ctx };
}
const tick = () => act(() => new Promise<void>(r => setTimeout(r, 20)));
const settings = () => JSON.parse(localStorage.getItem(KEY)!);

const resolveAll = (value: unknown) => act(async () => refreshes.forEach(r => r.resolve(value)));
const rejectLast = (message: string) => act(async () => refreshes[refreshes.length - 1].reject(new Error(message)));
const pending = () => waitFor(() => expect(refreshes.length).toBeGreaterThan(0));
const pass = (ms: number) => act(async () => { await vi.advanceTimersByTimeAsync(ms); });
const MINUTES = 60_000;

describe('late answers', () => {
  it('signing out while a refresh is pending keeps the player signed out', async () => {
    const { service, ctx } = await boot(acc('A', now() - 10));
    await pending();
    await act(() => ctx.current.updateUserSettings({ authMethod: 'offline', microsoftAccount: undefined, username: 'Player' }));
    await resolveAll(acc('A2', now() + 3600));
    await tick();
    expect(service.getUserSettings().authMethod).toBe('offline');
    expect(service.getUserSettings().microsoftAccount).toBeUndefined();
    expect(store.has('microsoft_account')).toBe(false);
  });

  it('changing account while a refresh is pending keeps the new account', async () => {
    const { service, ctx } = await boot(acc('A', now() - 10));
    await pending();
    await act(() => ctx.current.updateUserSettings({ microsoftAccount: acc('B', now() + 3600), username: 'B' }));
    await resolveAll(acc('A2', now() + 3600));
    await tick();
    expect(service.getUserSettings().microsoftAccount?.uuid).toBe('uuid-B');
    expect(store.get('microsoft_account')).toContain('FAKE-REFRESH-B');
  });

  it('an older answer does not overwrite the newer token sent by the launch', async () => {
    const { service } = await boot(acc('A', now() - 10));
    await pending();
    await act(async () => h.events.get('microsoft-token-refreshed')!({ payload: { ...acc('A', now() + 7200), refreshToken: 'FAKE-NEWER' } }));
    await resolveAll({ ...acc('A', now() + 3600), refreshToken: 'FAKE-OLDER' });
    await tick();
    expect(service.getUserSettings().microsoftAccount?.refreshToken).toBe('FAKE-NEWER');
  });

  it('ignores a launch event for another account, an older one, or one after signing out', async () => {
    const { service, ctx } = await boot(acc('A', now() + 3600));
    await tick();
    const send = (payload: unknown) => act(async () => h.events.get('microsoft-token-refreshed')!({ payload }));
    await send(acc('B', now() + 7200));
    await send({ ...acc('A', now() + 60), refreshToken: 'FAKE-OLDER' });
    expect(service.getUserSettings().microsoftAccount?.refreshToken).toBe('FAKE-REFRESH-A');
    await act(() => ctx.current.updateUserSettings({ authMethod: 'offline', microsoftAccount: undefined }));
    await send(acc('A', now() + 7200));
    expect(service.getUserSettings().authMethod).toBe('offline');
  });
});

describe('failures', () => {
  it.each(['uuid', 'username', 'accessToken', 'refreshToken'])('a refresh without %s does not replace the session', async field => {
    const { service } = await boot(acc('A', now() - 10));
    await pending();
    await resolveAll({ ...acc('A', now() + 3600), accessToken: 'FAKE-NEW', [field]: '' });
    await tick();
    expect(service.getUserSettings().microsoftAccount?.accessToken).toBe('FAKE-ACCESS-A');
    expect(store.get('microsoft_account')).toContain('FAKE-ACCESS-A');
  });

  it('temporary failures are retried a limited number of times and again when the network returns', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { service } = await boot(acc('A', now() - 10));
    await pass(1000);
    expect(refreshes.length).toBe(1);
    for (const wait of [1, 5, 15]) {
      await rejectLast('MICROSOFT_AUTH_UNAVAILABLE: error sending request');
      const before = refreshes.length;
      await pass(wait * MINUTES - 15_000);
      expect(refreshes.length).toBe(before);
      await pass(20_000);
      expect(refreshes.length).toBe(before + 1);
    }
    await rejectLast('MICROSOFT_AUTH_UNAVAILABLE: 503');
    await pass(120 * MINUTES);
    expect(refreshes.length).toBe(4);
    await act(async () => { window.dispatchEvent(new Event('online')); });
    await pass(1000);
    expect(refreshes.length).toBe(5);
    expect(service.getUserSettings().authMethod).toBe('microsoft');
    expect(service.getUserSettings().microsoftAccount?.refreshToken).toBe('FAKE-REFRESH-A');
  });

  it('a revoked session is reported once, not retried and not turned into offline', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const { service } = await boot(acc('A', now() - 10));
    await pass(1000);
    await rejectLast('MICROSOFT_SESSION_EXPIRED: invalid_grant');
    await act(async () => { window.dispatchEvent(new Event('online')); });
    await pass(120 * MINUTES);
    expect(refreshes.length).toBe(1);
    expect(toast.error).toHaveBeenCalledTimes(1);
    expect(service.getUserSettings().authMethod).toBe('microsoft');
    expect(service.getUserSettings().microsoftAccount?.refreshToken).toBe('FAKE-REFRESH-A');
  });

  it('a clock far ahead does not loop', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    await boot(acc('A', now() - 10));
    await pass(1000);
    for (let i = 0; i < 4; i++) {
      await act(async () => refreshes[i].resolve({ ...acc('A', now() - 5), refreshToken: `FAKE-ROTATED-${i}` }));
      await pass(20 * MINUTES);
    }
    await pass(120 * MINUTES);
    expect(refreshes.length).toBe(4);
  });

  it('a clock far behind does not refresh at once', async () => {
    await boot(acc('A', now() + 10 * 365 * 86400));
    await tick();
    expect(refreshes.length).toBe(0);
  });

  it('offline mode never refreshes', async () => {
    const { ctx } = await boot(acc('A', now() + 3600));
    await act(() => ctx.current.updateUserSettings({ authMethod: 'offline', microsoftAccount: undefined }));
    await tick();
    expect(refreshes.length).toBe(0);
  });
});

describe('credential store', () => {
  it('a write that fails after signing out does not bring the account back', async () => {
    let fail!: (_e: Error) => void;
    const { ctx } = await boot(acc('A', now() + 3600));
    await tick();
    setImpl = () => new Promise((_, reject) => { fail = reject; });
    await act(() => ctx.current.updateUserSettings({ microsoftAccount: acc('A', now() + 3600) }));
    await tick();
    await act(() => ctx.current.updateUserSettings({ authMethod: 'offline', microsoftAccount: undefined }));
    await act(async () => fail(new Error('store busy')));
    await tick();
    expect(settings().authMethod).toBe('offline');
    expect(settings().microsoftAccount).toBeUndefined();
  });

  it('a slow write cannot restore deleted credentials', async () => {
    let finish!: () => void;
    const { ctx } = await boot(acc('A', now() + 3600));
    await tick();
    setImpl = value => new Promise<void>(resolve => { finish = () => { store.set('microsoft_account', value); resolve(); }; });
    await act(() => ctx.current.updateUserSettings({ microsoftAccount: acc('A', now() + 3600) }));
    await tick();
    await act(() => ctx.current.updateUserSettings({ authMethod: 'offline', microsoftAccount: undefined }));
    await act(async () => finish());
    await tick();
    expect(store.has('microsoft_account')).toBe(false);
  });

  it('a slow read does not restore an account that was signed out meanwhile', async () => {
    localStorage.setItem(KEY, JSON.stringify({ authMethod: 'microsoft',
      microsoftAccount: { ...acc('A', now() + 3600), accessToken: '', refreshToken: '', tokensInSecureStore: true } }));
    let answer!: (_v: string) => void;
    const invoke = h.invoke;
    h.invoke = (cmd, args) => cmd === 'secure_store_get' ? new Promise<string>(r => { answer = r; }) : invoke(cmd, args);
    const { default: Service } = await import('../../services/launcherService');
    const service = Service.getInstance();
    const loading = service.loadSecureSettings();
    await new Promise(r => setTimeout(r, 0));
    service.saveUserSettings({ authMethod: 'offline', microsoftAccount: undefined });
    answer(JSON.stringify(acc('A', now() + 3600)));
    await loading;
    expect(service.getUserSettings().microsoftAccount).toBeUndefined();
  });
});
