import { beforeEach, describe, expect, it, vi } from 'vitest';
import { invoke } from '@tauri-apps/api/core';
import ModpackValidationService from '../modpackValidationService';
import { supabase } from '../supabaseClient';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn() }));
vi.mock('../supabaseClient', () => ({ supabase: { functions: { invoke: vi.fn() } } }));

const answer = (manifest: object, isModrinth: boolean, overrideFiles: string[] = []) =>
  vi.mocked(invoke).mockResolvedValue({ manifest: JSON.stringify(manifest), isModrinth, overrideFiles });

describe('validateModpackZipFromPath', () => {
  const service = ModpackValidationService.getInstance();

  beforeEach(() => vi.clearAllMocks());

  it('finds the mods without URL and which of them the pack already brings', async () => {
    answer({ name: 'Pack', files: [{ fileID: 1 }, { fileID: 2 }, { fileID: 3 }] }, false, ['overrides/resourcepacks/b.zip']);
    vi.mocked(supabase.functions.invoke).mockImplementation(async (_name, options: any) => ({
      data: {
        data: options.body.endpoint === '/mods/files'
          ? [
              { id: 1, modId: 1, fileName: 'a.jar', downloadUrl: null },
              { id: 2, modId: 2, fileName: 'b.zip', downloadUrl: '' },
              { id: 3, modId: 3, fileName: 'c.jar', downloadUrl: 'https://x/c.jar' },
            ]
          : [],
      },
      error: null,
    }));

    const result = await service.validateModpackZipFromPath('C:\\pack.zip');

    expect(invoke).toHaveBeenCalledWith('read_modpack_manifest', { filePath: 'C:\\pack.zip' });
    expect(result.success).toBe(true);
    expect(result.manifest?.name).toBe('Pack');
    expect(result.modsWithoutUrl.map((m) => m.fileName)).toEqual(['a.jar', 'b.zip']);
    expect(result.modsInOverrides).toEqual(['b.zip']);
  });

  it('accepts a Modrinth pack without asking CurseForge', async () => {
    answer({ name: 'MR', versionId: '2.0', dependencies: { minecraft: '1.21.1' } }, true);

    const result = await service.validateModpackZipFromPath('/pack.mrpack');

    expect(result).toMatchObject({ success: true, manifest: { name: 'MR', version: '2.0', minecraft: { version: '1.21.1' } } });
    expect(supabase.functions.invoke).not.toHaveBeenCalled();
  });

  it('keeps the backend text, which is what recognises a damaged ZIP', async () => {
    vi.mocked(invoke).mockRejectedValue('Not a valid ZIP file (x): invalid Zip archive: Could not find EOCD');

    const result = await service.validateModpackZipFromPath('/x.zip');

    expect(result.success).toBe(false);
    expect(result.error).toContain('Could not find EOCD');
  });
});
