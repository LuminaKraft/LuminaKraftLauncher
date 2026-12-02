// VirusTotal check of one file: hash first, upload only if VirusTotal does not know it.
// The API key stays in the OS credential store; this module never reads it.
import { invoke } from '@tauri-apps/api/core';

export const VT_KEY_NAME = 'virustotal_key';
export type ScanStatus = 'pending' | 'scanning' | 'clean' | 'suspicious' | 'blocked' | 'error';
export type VtErrorCode = 'VT_NO_KEY' | 'VT_INVALID_KEY' | 'VT_RATE_LIMIT' | 'VT_TOO_LARGE' | 'VT_NETWORK' | 'VT_ERROR';

interface VtResult { status: 'notFound' | 'pending' | 'clean' | 'suspicious' | 'malicious'; malicious: number; suspicious: number; analysisId?: string | null }

export interface ScanOutcome { status: ScanStatus; error?: VtErrorCode; malicious?: number; suspicious?: number }

const MAX_UPLOAD = 650 * 1024 * 1024; // API limit; over 32 MB the backend asks for a one-use upload URL
const POLL_EVERY_MS = 15_000;
const POLL_TRIES = 20;

export const toErrorCode = (e: unknown): VtErrorCode => {
  const m = String(e);
  const hit = (['VT_NO_KEY', 'VT_INVALID_KEY', 'VT_RATE_LIMIT', 'VT_TOO_LARGE', 'VT_NETWORK'] as const).find((c) => m.includes(c));
  return hit ?? 'VT_ERROR';
};

export const fromResult = (r: VtResult): ScanOutcome => ({
  status: r.status === 'malicious' ? 'blocked' : r.status === 'suspicious' ? 'suspicious' : r.status === 'clean' ? 'clean' : 'scanning',
  malicious: r.malicious,
  suspicious: r.suspicious,
});

export async function sha256Hex(file: Blob): Promise<string> {
  const digest = await crypto.subtle.digest('SHA-256', await file.arrayBuffer());
  return Array.from(new Uint8Array(digest)).map((b) => b.toString(16).padStart(2, '0')).join('');
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

export async function hasVirusTotalKey(): Promise<boolean> {
  try { return await invoke<boolean>('vt_has_key'); } catch { return false; }
}
export const saveVirusTotalKey = (key: string) => invoke('secure_store_set', { key: VT_KEY_NAME, value: key.trim() });
export const clearVirusTotalKey = () => invoke('secure_store_delete', { key: VT_KEY_NAME });

export async function scanFile(file: File, onScanning?: () => void): Promise<ScanOutcome> {
  try {
    const hash = await sha256Hex(file);
    let result = await invoke<VtResult>('vt_lookup', { sha256: hash });
    if (result.status === 'notFound') {
      if (file.size > MAX_UPLOAD) return { status: 'error', error: 'VT_TOO_LARGE' };
      onScanning?.();
      result = await invoke<VtResult>('vt_upload', new Uint8Array(await file.arrayBuffer()));
    } else if (result.status === 'pending') {
      onScanning?.();
    }
    for (let i = 0; result.status === 'pending' && i < POLL_TRIES; i++) {
      await sleep(POLL_EVERY_MS);
      result = result.analysisId
        ? await invoke<VtResult>('vt_poll', { analysisId: result.analysisId })
        : await invoke<VtResult>('vt_lookup', { sha256: hash });
    }
    if (result.status === 'pending' || result.status === 'notFound') return { status: 'error', error: 'VT_ERROR' };
    return fromResult(result);
  } catch (e) {
    return { status: 'error', error: toErrorCode(e) };
  }
}
