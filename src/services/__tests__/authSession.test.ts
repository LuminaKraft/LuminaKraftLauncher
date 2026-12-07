/**
 * LuminaKraft session: rejected requests, sign-in and sign-out (AUD-025, 026, 027, 030).
 * Real supabase-js and AuthService against a fake in-memory server. Fake JWTs, no network.
 */
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn() }));

const b64 = (o: unknown) => Buffer.from(JSON.stringify(o)).toString('base64url');
const jwt = `${b64({ alg: 'HS256', typ: 'JWT' })}.${b64({ sub: 'fake-user', exp: Math.floor(Date.now() / 1000) + 3600 })}.sig`;
const user = { id: 'fake-user', aud: 'authenticated', identities: [] };
const json = (status: number, body: unknown) => new Response(JSON.stringify(body), { status, headers: { 'content-type': 'application/json' } });

let calls: string[];
let handler: (_url: string) => Promise<Response> | Response | undefined;

afterEach(() => { vi.useRealTimers(); vi.unstubAllGlobals(); });

beforeEach(() => {
  localStorage.clear(); vi.resetModules(); calls = []; handler = () => undefined;
  vi.stubGlobal('fetch', async (input: any) => {
    const url = String(input?.url ?? input);
    calls.push(url);
    const custom = await handler(url);
    if (custom) return custom;
    if (url.includes('/auth/v1/user')) return json(200, user);
    if (url.includes('/auth/v1/logout')) return new Response(null, { status: 204 });
    return json(200, {});
  });
});

async function signedIn() {
  const { supabase } = await import('../supabaseClient');
  const { default: Auth } = await import('../authService');
  const { error } = await supabase.auth.setSession({ access_token: jwt, refresh_token: 'FAKE-SB-REFRESH' });
  expect(error).toBeNull();
  return { supabase, auth: Auth.getInstance() };
}
const session = async (s: any) => (await s.auth.getSession()).data.session;

const requests = (part: string) => calls.filter(c => c.includes(part));
const rejected = () => json(401, { code: 'bad_jwt', msg: 'invalid JWT: token is expired' });
const renewed = () => json(200, { access_token: jwt, refresh_token: 'FAKE-SB-REFRESH-2', token_type: 'bearer', expires_in: 3600, user });

/** /auth/v1/user rejects until the session has been renewed */
function expiredUntilRenewed() {
  let ok = false;
  handler = url => {
    if (url.includes('grant_type=refresh_token')) { ok = true; return renewed(); }
    if (url.includes('/auth/v1/user') && !ok) return rejected();
    return undefined;
  };
}

describe('rejected requests', () => {
  it.each(['getDiscordAccount', 'shouldSyncDiscordRoles'] as const)('%s renews the session instead of signing out', async method => {
    const { supabase, auth } = await signedIn();
    expiredUntilRenewed();
    await auth[method]();
    expect(requests('/logout')).toEqual([]);
    expect((await session(supabase))?.refresh_token).toBe('FAKE-SB-REFRESH-2');
  });

  it('several rejections at once renew only once', async () => {
    const { auth } = await signedIn();
    expiredUntilRenewed();
    await Promise.all([auth.getDiscordAccount(), auth.shouldSyncDiscordRoles(), auth.getDiscordAccount()]);
    expect(requests('grant_type=refresh_token')).toHaveLength(1);
    expect(requests('/logout')).toEqual([]);
  });

  it.each([429, 500, 502, 503])('HTTP %i while renewing keeps the session', async status => {
    const { supabase, auth } = await signedIn();
    handler = url => url.includes('grant_type=refresh_token') ? json(status, { msg: 'later' })
      : url.includes('/auth/v1/user') ? rejected() : undefined;
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const run = auth.getDiscordAccount();
    await vi.advanceTimersByTimeAsync(60_000);
    await run;
    expect(requests('/logout')).toEqual([]);
    expect((await session(supabase))?.refresh_token).toBe('FAKE-SB-REFRESH');
  });

  it('a lost connection while renewing keeps the session', async () => {
    const { supabase, auth } = await signedIn();
    handler = url => {
      if (url.includes('grant_type=refresh_token')) throw new TypeError('Failed to fetch');
      return url.includes('/auth/v1/user') ? rejected() : undefined;
    };
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const run = auth.getDiscordAccount();
    await vi.advanceTimersByTimeAsync(60_000);
    await run;
    expect((await session(supabase))?.refresh_token).toBe('FAKE-SB-REFRESH');
  });

  it.each([
    [400, { code: '22023', message: 'bad request' }],
    [403, { code: '42501', message: 'permission denied for table users' }],
  ])('HTTP %i on the profile is not a session problem', async (status, body) => {
    const { supabase, auth } = await signedIn();
    handler = url => url.includes('/rest/v1/users') ? json(status, body) : undefined;
    await auth.getDiscordAccount();
    expect(requests('grant_type=refresh_token')).toEqual([]);
    expect(requests('/logout')).toEqual([]);
    expect(await session(supabase)).not.toBeNull();
  });

  it('a 503 reading the user leaves everything alone', async () => {
    const { supabase, auth } = await signedIn();
    handler = url => url.includes('/auth/v1/user') ? json(503, { msg: 'Service Unavailable' }) : undefined;
    await auth.getDiscordAccount();
    expect(requests('/logout')).toEqual([]);
    expect(await session(supabase)).not.toBeNull();
  });

  it('a revoked session is closed on this device only', async () => {
    const { supabase, auth } = await signedIn();
    handler = url => url.includes('grant_type=refresh_token')
      ? json(400, { code: 'refresh_token_not_found', msg: 'Invalid Refresh Token' })
      : url.includes('/auth/v1/user') ? rejected() : undefined;
    await auth.getDiscordAccount();
    expect(requests('scope=global')).toEqual([]);
    expect(await session(supabase)).toBeNull();
  });

  it('a user that no longer exists is closed on this device only', async () => {
    const { supabase, auth } = await signedIn();
    handler = url => url.includes('/auth/v1/user')
      ? json(403, { code: 'user_not_found', msg: 'User from sub claim in JWT does not exist' }) : undefined;
    await auth.getDiscordAccount();
    expect(requests('scope=global')).toEqual([]);
    expect(await session(supabase)).toBeNull();
  });
});

describe('sign out and sign in', () => {
  it('signing out affects this session only', async () => {
    const { supabase, auth } = await signedIn();
    await expect(auth.signOutSupabase()).resolves.toEqual({ remote: true });
    expect(requests('/logout')).toHaveLength(1);
    expect(requests('/logout')[0]).toContain('scope=local');
    expect(await session(supabase)).toBeNull();
  });

  it.each(['offline', 500])('signs out locally and says the server was not told (%s)', async failure => {
    const { supabase, auth } = await signedIn();
    const events: string[] = [];
    supabase.auth.onAuthStateChange(event => { events.push(event); });
    localStorage.setItem('discord_provider_refresh_token', 'FAKE-DISCORD');
    handler = url => {
      if (!url.includes('/logout')) return undefined;
      if (failure === 'offline') throw new TypeError('Failed to fetch');
      return json(500, { msg: 'down' });
    };
    await expect(auth.signOutSupabase()).resolves.toEqual({ remote: false });
    expect(await session(supabase)).toBeNull();
    expect(events).toContain('SIGNED_OUT');
    expect(localStorage.getItem('discord_provider_refresh_token')).toBeNull();
  });

  it('a renewal still running cannot restore a closed session', async () => {
    const { supabase, auth } = await signedIn();
    let release!: () => void;
    handler = url => {
      if (url.includes('/logout')) throw new TypeError('Failed to fetch');
      return url.includes('grant_type=refresh_token')
        ? new Promise<Response>(r => { release = () => r(renewed()); }) : undefined;
    };
    const renewing = supabase.auth.refreshSession();
    await vi.waitFor(() => expect(release).toBeDefined());
    const leaving = auth.signOutSupabase();
    release();
    await Promise.all([renewing, leaving]);
    expect(localStorage.getItem('luminakraft-auth')).toBeNull();
    expect(await session(supabase)).toBeNull();
  });

  it('a role sync still running does not save the previous Discord token', async () => {
    const { auth } = await signedIn();
    localStorage.setItem('discord_provider_refresh_token', 'FAKE-DISCORD-A');
    let release!: () => void;
    handler = url => url.includes('/functions/v1/sync-discord-roles')
      ? new Promise<Response>(r => { release = () => r(json(200, { success: true, newRefreshToken: 'FAKE-DISCORD-A2' })); })
      : undefined;
    const syncing = auth.syncDiscordRoles();
    await vi.waitFor(() => expect(release).toBeDefined());
    await auth.signOutSupabase();
    release();
    await expect(syncing).resolves.toBe(false);
    expect(localStorage.getItem('discord_provider_refresh_token')).toBeNull();
  });

  it('a sign-in whose session is rejected is reported, and a later good one works', async () => {
    const { supabase, auth } = await signedIn();
    await auth.signOutSupabase();
    const failed = vi.fn();
    window.addEventListener('luminakraft:sign-in-failed', failed);
    const apply = () => (auth as unknown as { applyOAuthSession(_a: string, _r: string): Promise<void> })
      .applyOAuthSession(jwt, 'FAKE-SB-REFRESH');
    handler = url => url.includes('/auth/v1/user') ? rejected() : undefined;
    await expect(apply()).rejects.toBeTruthy();
    expect(failed).toHaveBeenCalledTimes(1);
    expect(await session(supabase)).toBeNull();
    handler = () => undefined;
    await apply();
    expect(await session(supabase)).not.toBeNull();
    window.removeEventListener('luminakraft:sign-in-failed', failed);
  });
});

describe('slow sign-in', () => {
  type Apply = { applyOAuthSession(_a: string, _r: string): Promise<void> };
  const events = () => {
    const seen = { failed: vi.fn(), pending: vi.fn() };
    window.addEventListener('luminakraft:sign-in-failed', seen.failed);
    window.addEventListener('luminakraft:sign-in-pending', seen.pending);
    return seen;
  };
  /** The next /auth/v1/user request waits until released */
  const holdUser = () => {
    const held: { release?: (_r?: Response) => void } = {};
    handler = url => url.includes('/auth/v1/user') && !held.release
      ? new Promise<Response>(resolve => { held.release = (response = json(200, user)) => resolve(response); }) : undefined;
    return held;
  };

  it('is announced as slow, not failed, and completes', async () => {
    const { supabase, auth } = await signedIn();
    await auth.signOutSupabase();
    const seen = events();
    const held = holdUser();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const applying = (auth as unknown as Apply).applyOAuthSession(jwt, 'FAKE-SB-REFRESH');
    await vi.advanceTimersByTimeAsync(11_000);
    expect(seen.pending).toHaveBeenCalledTimes(1);
    expect(seen.failed).not.toHaveBeenCalled();
    held.release!();
    await applying;
    expect(await session(supabase)).not.toBeNull();
  });

  it('does not restore a session the player closed meanwhile', async () => {
    const { supabase, auth } = await signedIn();
    await auth.signOutSupabase();
    const seen = events();
    const held = holdUser();
    const applying = (auth as unknown as Apply).applyOAuthSession(jwt, 'FAKE-SB-LATE').catch(error => String(error));
    await vi.waitFor(() => expect(held.release).toBeDefined());
    const closing = auth.signOutSupabase();
    held.release!();
    await closing;
    expect(await applying).toContain('superseded');
    expect(localStorage.getItem('luminakraft-auth')).toBeNull();
    expect(await session(supabase)).toBeNull();
    expect(seen.failed).not.toHaveBeenCalled();
  });

  it('does not replace a newer sign-in', async () => {
    const { auth } = await signedIn();
    await auth.signOutSupabase();
    const held = holdUser();
    const apply = (token: string) => (auth as unknown as Apply).applyOAuthSession(jwt, token).catch(error => String(error));
    const older = apply('FAKE-SB-OLDER');
    await vi.waitFor(() => expect(held.release).toBeDefined());
    const newer = apply('FAKE-SB-NEWER');
    held.release!();
    expect(await older).toContain('superseded');
    expect(await newer).toBeUndefined();
    expect(localStorage.getItem('luminakraft-auth')).toContain('FAKE-SB-NEWER');
  });
});

describe('Microsoft sign-in', () => {
  it.each(['uuid', 'username', 'accessToken', 'refreshToken'])('refuses an account without %s', async field => {
    const { auth } = await signedIn();
    const { invoke } = await import('@tauri-apps/api/core');
    const account = { uuid: 'u', username: 'Fake', accessToken: 'FAKE-A', refreshToken: 'FAKE-R', [field]: '' };
    vi.mocked(invoke).mockImplementation(async command => command === 'authenticate_microsoft' ? account : 'FAKE-CODE');
    await expect(auth.authenticateWithMicrosoftModal()).rejects.toThrow('MICROSOFT_AUTH_UNAVAILABLE');
  });
});
