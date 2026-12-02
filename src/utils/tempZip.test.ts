import { describe, expect, it } from 'vitest';
import { fileNameOf, tempZipName } from './tempZip';

describe('tempZipName', () => {
  it.each([
    String.raw`C:\Users\ana\Downloads\pack.zip`,
    '/home/ana/Downloads/pack.zip',
    'C:/Users/ana/Downloads/pack.zip',
  ])('keeps only the file name of %s', (path) => {
    expect(fileNameOf(path)).toBe('pack.zip');
    expect(tempZipName(path, 5)).toBe('luminakraft-modpack-5-pack.zip');
  });
});
