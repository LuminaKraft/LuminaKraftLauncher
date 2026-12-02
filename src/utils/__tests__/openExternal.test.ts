import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { openExternal, privacyPolicyUrl, DISCORD_INVITE_URL } from '../openExternal';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));

describe('openExternal', () => {
  const openSpy = vi.spyOn(window, 'open').mockImplementation(() => null);

  beforeEach(() => {
    vi.mocked(invoke).mockReset();
    openSpy.mockClear();
  });

  afterEach(() => {
    delete (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__;
  });

  it('asks the backend to open the link', async () => {
    vi.mocked(invoke).mockResolvedValue(undefined);
    await openExternal('https://example.com');
    expect(invoke).toHaveBeenCalledWith('open_url', { url: 'https://example.com' });
    expect(openSpy).not.toHaveBeenCalled();
  });

  it('falls back to window.open outside Tauri (plain browser)', async () => {
    vi.mocked(invoke).mockRejectedValue(new Error('no tauri'));
    await openExternal('https://example.com');
    expect(openSpy).toHaveBeenCalledWith('https://example.com', '_blank', 'noopener,noreferrer');
  });

  it('keeps the backend refusal inside Tauri instead of opening it another way', async () => {
    (window as unknown as Record<string, unknown>).__TAURI_INTERNALS__ = {};
    vi.mocked(invoke).mockRejectedValue(new Error('Refusing to open non-web URL'));
    await expect(openExternal('file:///C:/Windows/notepad.exe')).rejects.toThrow('Refusing');
    expect(openSpy).not.toHaveBeenCalled();
  });

  it('exposes the shared Discord invite', () => {
    expect(DISCORD_INVITE_URL).toBe('https://discord.gg/5wwpdpu83K');
  });
});

describe('privacyPolicyUrl', () => {
  it('points Spanish to /privacy and every other language to /en/privacy', () => {
    expect(privacyPolicyUrl('es')).toBe('https://luminakraft.com/privacy');
    expect(privacyPolicyUrl('es-MX')).toBe('https://luminakraft.com/privacy');
    expect(privacyPolicyUrl('en')).toBe('https://luminakraft.com/en/privacy');
    expect(privacyPolicyUrl('fr')).toBe('https://luminakraft.com/en/privacy');
  });
});
