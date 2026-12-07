/**
 * SEC-05: every browser login sends the website one `port` value that carries the attempt's
 * state without being able to change where the tokens are posted.
 */
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(async () => () => {}) }));

const PORT = 51234;
const opened: string[] = [];
const states: string[] = [];

beforeEach(() => {
  opened.length = 0;
  states.length = 0;
  localStorage.clear();
  vi.mocked(invoke).mockImplementation(async (command: string, args?: any) => {
    if (command === 'start_oauth_server') { states.push(args.state); return PORT; }
    if (command === 'open_url') opened.push(args.url);
    return undefined;
  });
});

/** What auth-callback does with the parameter it receives */
function target(page: string) {
  const port = new URL(page).searchParams.get('port')!;
  return { port, post: new URL(`http://localhost:${port}`) };
}

describe('browser login callback', () => {
  it.each([
    ['signInToLuminaKraftAccount', 'sign-in'],
    ['signUpLuminaKraftAccount', 'sign-up'],
  ] as const)('%s', async (method, page) => {
    const { default: Auth } = await import('../authService');
    await Auth.getInstance()[method]();
    await Auth.getInstance()[method]();

    expect(opened).toHaveLength(2);
    opened.forEach((url, attempt) => {
      expect(url.startsWith(`https://luminakraft.com/auth/${page}?launcher=true&port=`)).toBe(true);
      const { port, post } = target(url);
      expect(states[attempt]).toMatch(/^[0-9a-f]{64}$/);
      expect(port).toBe(`${PORT}?${states[attempt]}`);
      expect([post.protocol, post.hostname, post.port, post.pathname]).toEqual(['http:', 'localhost', String(PORT), '/']);
      expect(post.search).toBe(`?${states[attempt]}`);
      expect(post.username + post.password + post.hash).toBe('');
    });
    expect(states[0]).not.toBe(states[1]);
  });

  it('linking Discord asks to come back with the same value', async () => {
    const { supabase } = await import('../supabaseClient');
    const { default: Auth } = await import('../authService');
    let redirectTo = '';
    vi.spyOn(supabase.auth, 'getSession').mockResolvedValue({ data: { session: null }, error: null });
    vi.spyOn(supabase.auth, 'signInWithOAuth').mockImplementation(async ({ options }: any) => {
      redirectTo = options.redirectTo;
      return { data: { url: 'https://provider.test/authorize', provider: 'discord' }, error: null };
    });

    expect(await Auth.getInstance().linkDiscordAccount()).toBe(true);
    expect(redirectTo.startsWith('https://luminakraft.com/auth-callback?launcher=true&port=')).toBe(true);
    expect(target(redirectTo).port).toBe(`${PORT}?${states[0]}`);
  });
});
