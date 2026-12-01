import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import type { JvmProfile } from '../types/launcher';

/** Order shown in the selectors. "off" launches exactly as before. */
export const JVM_PROFILES: readonly JvmProfile[] = ['off', 'low', 'balanced', 'high'];

export interface JvmProfileFallbackPayload {
  profile?: string;
  /** Up to 5 lines of what Java said, already redacted in Rust */
  stderr?: string[];
}

/** Modpacks whose fallback dialog was already shown in this launcher session */
const shownThisSession = new Set<string>();

/** Test helper */
export function resetJvmProfileFallbackNotices(): void {
  shownThisSession.clear();
}

/**
 * Listens for `jvm-profile-fallback-<id>` (Java rejected the profile, the game was
 * launched without it) and calls `onFallback` once per session and modpack.
 * Later fallbacks are only written to launcher.log by Rust.
 */
export function listenJvmProfileFallback(
  modpackId: string,
  onFallback: (_details: string) => void,
): Promise<() => void> {
  return listen<JvmProfileFallbackPayload>(`jvm-profile-fallback-${modpackId}`, (event) => {
    if (shownThisSession.has(modpackId)) return;
    shownThisSession.add(modpackId);
    const payload = event.payload ?? {};
    const lines = Array.isArray(payload.stderr) ? payload.stderr : [];
    const details = [
      payload.profile ? `Profile: ${payload.profile}` : null,
      ...lines,
    ].filter(Boolean).join('\n');
    onFallback(details);
  });
}

/**
 * "Back to Off" from the incompatible-profile dialog: turns the Java profile off for
 * this modpack only (other modpacks and the global setting are untouched).
 */
export function turnOffInstanceJvmProfile(modpackId: string): Promise<void> {
  return invoke('update_instance_jvm_settings', { modpackId, jvmProfile: 'off' });
}
