import { beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import { remove, writeFile } from '@tauri-apps/plugin-fs';
import { createZipWithOverrides } from '../modpackOverridesZip';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('@tauri-apps/api/path', () => ({
  appDataDir: vi.fn(async () => '/app'),
  join: vi.fn(async (...parts: string[]) => parts.join('/')),
}));
vi.mock('@tauri-apps/plugin-fs', () => ({
  mkdir: vi.fn(async () => {}),
  remove: vi.fn(async () => {}),
  writeFile: vi.fn(async () => {}),
}));

// A stand-in for File: only name, size and slice().arrayBuffer() are used
const fakeFile = (name: string, size: number) => ({
  name,
  size,
  slice: (start: number, end: number) => ({
    arrayBuffer: async () => new ArrayBuffer(Math.max(0, Math.min(end, size) - start)),
  }),
}) as unknown as File;

describe('createZipWithOverrides', () => {
  beforeEach(() => {
    vi.clearAllMocks();
    vi.mocked(invoke).mockResolvedValue(undefined);
  });

  it('passes Rust paths only, and leaves an original on disk where it is', async () => {
    const output = await createZipWithOverrides({ original: 'C:\\packs\\pack.zip', addedFiles: [fakeFile('a.jar', 3)] });

    expect(output).toMatch(/^\/app\/temp\/luminakraft-modpack-\d+-pack\.zip$/);
    expect(writeFile).toHaveBeenCalledTimes(1);
    expect(invoke).toHaveBeenCalledWith('create_modpack_with_overrides', {
      originalZipPath: 'C:\\packs\\pack.zip',
      addedFilePaths: [expect.stringMatching(/^\/app\/temp\/overrides-[^/]+\/files\/a\.jar$/)],
      outputZipPath: output,
    });
  });

  it('copies a file held by the page in chunks and reports the progress', async () => {
    const progress: number[] = [];
    const size = 9 * 1024 * 1024;

    await createZipWithOverrides({
      original: fakeFile('pack.zip', size),
      addedFiles: [],
      outputPath: '/out.zip',
      onCopyProgress: (fraction) => progress.push(fraction),
    });

    expect(vi.mocked(writeFile).mock.calls.map((call) => call[2])).toEqual([{ append: false }, { append: true }, { append: true }]);
    expect(progress[progress.length - 1]).toBe(1);
  });

  it('removes the copies when Rust fails', async () => {
    vi.mocked(invoke).mockRejectedValue('boom');

    await expect(createZipWithOverrides({ original: '/pack.zip', addedFiles: [] })).rejects.toBe('boom');

    expect(remove).toHaveBeenCalledWith(expect.stringContaining('/app/temp/overrides-'), { recursive: true });
  });
});
