import { describe, it, expect } from 'vitest';
import JSZip from 'jszip';
import { extractZipInstancePaths } from '../modpackZipPaths';

async function zipWith(entries: string[]): Promise<File> {
  const zip = new JSZip();
  for (const entry of entries) {
    if (entry.endsWith('/')) zip.folder(entry.slice(0, -1));
    else zip.file(entry, 'x');
  }
  const blob = await zip.generateAsync({ type: 'blob' });
  return new File([blob], 'pack.zip');
}

describe('extractZipInstancePaths', () => {
  it('lists overrides paths with every parent folder, sorted and without duplicates', async () => {
    const file = await zipWith([
      'manifest.json',
      'overrides/config/a.toml',
      'overrides/config/sub/b.toml',
      'overrides/options.txt',
    ]);
    expect(await extractZipInstancePaths(file)).toEqual([
      'config',
      'config/a.toml',
      'config/sub',
      'config/sub/b.toml',
      'options.txt',
    ]);
  });

  it('also understands Modrinth client-overrides and ignores everything else', async () => {
    const file = await zipWith([
      'modrinth.index.json',
      'client-overrides/shaderpacks/x.zip',
      'server-overrides/mods/s.jar',
      'other/file.txt',
    ]);
    expect(await extractZipInstancePaths(file)).toEqual(['shaderpacks', 'shaderpacks/x.zip']);
  });

  it('returns nothing for a zip without overrides', async () => {
    expect(await extractZipInstancePaths(await zipWith(['manifest.json']))).toEqual([]);
  });

  it('handles explicit folder entries and the bare overrides folder', async () => {
    const file = await zipWith(['overrides/', 'overrides/config/', 'overrides/config/a.toml']);
    expect(await extractZipInstancePaths(file)).toEqual(['config', 'config/a.toml']);
  });
});
