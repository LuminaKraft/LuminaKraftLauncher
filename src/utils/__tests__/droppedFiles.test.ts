import { describe, it, expect } from 'vitest';
import JSZip from 'jszip';
import {
  sanitizeRelPath, classifyDroppedPath, admit, buildTree, checkState, addSelectedToZip, shouldWalkDir,
  MAX_FILE_BYTES, type DroppedFile,
} from '../droppedFiles';

const file = (name: string, size = 3) => new File([new Uint8Array(size)], name);
const big = (size: number) => ({ size, name: 'x.jar', arrayBuffer: async () => new ArrayBuffer(0) }) as unknown as File;

describe('sanitizeRelPath', () => {
  it('rejects traversal, absolute paths, drives and reserved names', () => {
    for (const bad of ['../x.jar', 'mods/../../x.jar', '/etc/passwd', 'C:/Windows/x.jar', 'mods//a.jar', 'mods/a.jar.', 'mods/con.jar', 'mods/a<b>.jar', '']) {
      expect(sanitizeRelPath(bad), bad).toBeNull();
    }
  });
  it('normalizes backslashes', () => {
    expect(sanitizeRelPath('mods\\a.jar')).toBe('mods/a.jar');
  });
});

describe('classifyDroppedPath', () => {
  it('keeps allowed folders and strips the wrapper folder that was dropped', () => {
    expect(classifyDroppedPath('/mods/a.jar')).toEqual({ path: 'mods/a.jar' });
    expect(classifyDroppedPath('/MyPack/config/sub/a.toml')).toEqual({ path: 'config/sub/a.toml' });
    expect(classifyDroppedPath('/kubejs/server_scripts/a.js')).toEqual({ path: 'kubejs/server_scripts/a.js' });
  });
  it('sends loose files to mods/ or config/', () => {
    expect(classifyDroppedPath('a.jar')).toEqual({ path: 'mods/a.jar' });
    expect(classifyDroppedPath('a.toml')).toEqual({ path: 'config/a.toml' });
    expect(classifyDroppedPath('a.cfg')).toEqual({ path: 'config/a.cfg' });
  });
  it('rejects unknown folders, unknown loose types and executables', () => {
    expect(classifyDroppedPath('/saves/world/level.dat')).toEqual({ reason: 'notAllowed' });
    expect(classifyDroppedPath('notes.txt')).toEqual({ reason: 'notAllowed' });
    expect(classifyDroppedPath('/mods/evil.exe')).toEqual({ reason: 'blockedType' });
    expect(classifyDroppedPath('/mods/../x.jar')).toEqual({ reason: 'unsafePath' });
  });
});

describe('admit', () => {
  it('enforces the size limit and drops duplicates', () => {
    const { accepted, rejected } = admit([
      { rawPath: '/mods/a.jar', file: file('a.jar') },
      { rawPath: 'a.jar', file: file('a.jar') },
      { rawPath: '/mods/huge.jar', file: big(MAX_FILE_BYTES + 1) },
      { rawPath: '/mods/../x.jar', file: file('x.jar') },
    ]);
    expect(accepted.map((a) => a.path)).toEqual(['mods/a.jar']);
    expect(rejected.map((r) => r.reason)).toEqual(['fileTooLarge', 'unsafePath']);
  });
});

describe('tree and zip', () => {
  const files: DroppedFile[] = [
    { path: 'mods/a.jar', file: file('a.jar'), selected: true },
    { path: 'mods/b.jar', file: file('b.jar'), selected: false },
    { path: 'config/c.toml', file: file('c.toml'), selected: true },
  ];
  it('builds folders with all/some/none check state', () => {
    const tree = buildTree(files);
    const mods = tree.find((n) => n.name === 'mods')!;
    const config = tree.find((n) => n.name === 'config')!;
    expect(checkState(mods, files)).toBe('some');
    expect(checkState(config, files)).toBe('all');
  });
  it('writes only selected files under the prefix', async () => {
    const zip = new JSZip();
    await addSelectedToZip(zip, files, 'overrides/');
    expect(Object.keys(zip.files).filter((n) => !n.endsWith('/')).sort()).toEqual(['overrides/config/c.toml', 'overrides/mods/a.jar']);
  });
  it('refuses an unsafe path even if it got into the list', async () => {
    const zip = new JSZip();
    await addSelectedToZip(zip, [{ path: '../evil.jar', file: file('e.jar'), selected: true }], 'overrides/');
    expect(Object.keys(zip.files)).toEqual([]);
  });
});

describe('shouldWalkDir', () => {
  it('opens the dropped folder, allowed folders and wrapper/allowed pairs', () => {
    expect(shouldWalkDir('/MyPack')).toBe(true);
    expect(shouldWalkDir('/mods')).toBe(true);
    expect(shouldWalkDir('/mods/client')).toBe(true);
    expect(shouldWalkDir('/MyPack/config')).toBe(true);
    expect(shouldWalkDir('/MyPack/config/jei')).toBe(true);
  });

  it('does not open the heavy folders of a whole .minecraft', () => {
    expect(shouldWalkDir('/.minecraft/saves')).toBe(false);
    expect(shouldWalkDir('/.minecraft/versions')).toBe(false);
    expect(shouldWalkDir('/.minecraft/logs')).toBe(false);
    expect(shouldWalkDir('/saves/world/region')).toBe(false);
    expect(shouldWalkDir(String.raw`\saves\world\region`)).toBe(false); // Windows separators
  });
});
