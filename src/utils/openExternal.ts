import { invoke } from '@tauri-apps/api/core';

/** Community invite shared by every "Join Discord" button in the launcher */
export const DISCORD_INVITE_URL = 'https://discord.gg/5wwpdpu83K';

/** Privacy policy page on the website: Spanish at /privacy, English at /en/privacy */
export const privacyPolicyUrl = (language: string): string =>
  language.toLowerCase().startsWith('es') ? 'https://luminakraft.com/privacy' : 'https://luminakraft.com/en/privacy';

/**
 * Open a web link in the player's default browser.
 *
 * The Rust `open_url` command only accepts web links and rejects anything else.
 * When it rejects inside the real app that refusal must stand, so it is rethrown
 * and never retried with `window.open`. The `window.open` fallback is only for a
 * plain browser (dev server, tests) where Tauri does not exist at all.
 */
export async function openExternal(url: string): Promise<void> {
  try {
    await invoke('open_url', { url });
  } catch (error) {
    const insideTauri = typeof window !== 'undefined' && '__TAURI_INTERNALS__' in window;
    if (insideTauri) throw error;
    window.open(url, '_blank', 'noopener,noreferrer');
  }
}
