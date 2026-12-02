import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { scanFile } from '../virusTotal';

const invokeMock = vi.mocked(invoke);
const realSetTimeout = setTimeout;

// Hashing (crypto.subtle) finishes on real time, so give it a moment, then move the fake clock
async function finish<T>(pending: Promise<T>, rounds: number): Promise<T> {
  for (let i = 0; i < rounds; i++) {
    await new Promise((r) => realSetTimeout(r, 20));
    await vi.advanceTimersByTimeAsync(66_000);
  }
  return pending;
}

// A stand-in for File: scanFile only needs size and arrayBuffer()
const fakeFile = (bytes = 4) => ({ size: bytes, arrayBuffer: async () => new ArrayBuffer(bytes) }) as unknown as File;
const clean = { status: 'clean', malicious: 0, suspicious: 0 };
const notFound = { status: 'notFound', malicious: 0, suspicious: 0 };

describe('scanFile', () => {
  beforeEach(() => { vi.useFakeTimers(); invokeMock.mockReset(); });
  afterEach(() => vi.useRealTimers());

  it('does not upload a file VirusTotal already knows', async () => {
    invokeMock.mockResolvedValueOnce(clean);
    const out = await scanFile(fakeFile());
    expect(out.status).toBe('clean');
    expect(invokeMock).toHaveBeenCalledTimes(1);
  });

  it('waits and retries when VirusTotal answers with a rate limit', async () => {
    invokeMock.mockRejectedValueOnce('VT_RATE_LIMIT').mockResolvedValueOnce(clean);
    const pending = scanFile(fakeFile());
    expect((await finish(pending, 1)).status).toBe('clean');
    expect(invokeMock).toHaveBeenCalledTimes(2);
  });

  it('gives up with VT_RATE_LIMIT after the retries', async () => {
    invokeMock.mockRejectedValue('VT_RATE_LIMIT');
    const pending = scanFile(fakeFile());
    expect(await finish(pending, 4)).toEqual({ status: 'error', error: 'VT_RATE_LIMIT' });
    expect(invokeMock).toHaveBeenCalledTimes(4); // first try + 3 retries
  });

  it('does not retry other errors', async () => {
    invokeMock.mockRejectedValue('VT_INVALID_KEY');
    expect(await scanFile(fakeFile())).toEqual({ status: 'error', error: 'VT_INVALID_KEY' });
    expect(invokeMock).toHaveBeenCalledTimes(1);
  });

  it('does not upload a file removed while its lookup was running', async () => {
    invokeMock.mockResolvedValueOnce(notFound);
    const out = await scanFile(fakeFile(), undefined, () => true);
    expect(out.status).toBe('pending');
    expect(invokeMock).toHaveBeenCalledTimes(1); // lookup only, no vt_upload
  });
});
