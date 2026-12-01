import { describe, it, expect } from 'vitest';
import { canRunWithoutCatalog, importedModpackId, importedModpackName } from '../importedModpack';

describe('canRunWithoutCatalog', () => {
  it('lets an imported modpack (not in the catalog) launch, stop, repair and reinstall', () => {
    expect(canRunWithoutCatalog('launch')).toBe(true);
    expect(canRunWithoutCatalog('stop')).toBe(true);
    expect(canRunWithoutCatalog('repair')).toBe(true);
    expect(canRunWithoutCatalog('reinstall')).toBe(true);
  });

  it('still needs the catalog to download: install and update', () => {
    expect(canRunWithoutCatalog('install')).toBe(false);
    expect(canRunWithoutCatalog('update')).toBe(false);
  });
});

describe('importedModpackName', () => {
  it('uses the manifest name when there is one', () => {
    expect(importedModpackName('My Pack', 'C:\\x\\file.zip')).toBe('My Pack');
  });

  it('falls back to the file name on Windows and Unix paths', () => {
    expect(importedModpackName(undefined, 'C:\\Users\\me\\Documents\\3213 1.0.0.mrpack')).toBe('3213 1.0.0');
    expect(importedModpackName('', '/home/me/pack.ZIP')).toBe('pack');
  });
});

describe('importedModpackId', () => {
  it('keeps the case and replaces unsafe characters', () => {
    expect(importedModpackId('My Pack: v2/beta', 'x.zip')).toBe('My_Pack_v2_beta');
  });

  it('gives the same id for the UI state and the backend install', () => {
    // Both LauncherContext and LauncherService call this; a lowercased copy in one
    // of them made Cancel look for an install that did not exist
    const path = 'C:\\Users\\me\\Documents\\Mi Pack.zip';
    expect(importedModpackId(undefined, path)).toBe('Mi_Pack');
  });
});
