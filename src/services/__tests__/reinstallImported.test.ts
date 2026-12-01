/**
 * Reinstall of a modpack imported from a file: it is not in the catalog, so the
 * player picks the file again and it must be the same modpack.
 */
import { describe, it, expect, beforeEach, vi } from 'vitest';

const invokeMock = vi.fn();
const openMock = vi.fn();

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
vi.mock('@tauri-apps/plugin-fs', () => ({ readFile: vi.fn() }));
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: (...args: unknown[]) => openMock(...args) }));
vi.mock('../supabaseClient', () => ({
  supabase: {
    from: () => ({ select: () => ({ limit: () => Promise.resolve({ error: null }) }) }),
    auth: { getUser: () => Promise.resolve({ data: { user: null } }) },
    rpc: () => Promise.resolve({ data: null, error: null }),
  },
}));
vi.mock('../authService', () => ({
  default: { getInstance: () => ({ getSupabaseAccessToken: () => Promise.resolve(null) }) },
}));

/** What the backend's `read_modpack_manifest` answers for a .mrpack with this name */
function mrpackManifest(name: string) {
  return {
    isModrinth: true,
    manifest: JSON.stringify({
      name,
      versionId: '5.4.1',
      dependencies: { minecraft: '1.20.1', 'fabric-loader': '0.14.23' },
      files: [],
    }),
  };
}

/** invoke() answers the manifest request and leaves every other command undefined */
function answerManifestWith(name: string) {
  invokeMock.mockImplementation((command: string) =>
    Promise.resolve(command === 'read_modpack_manifest' ? mrpackManifest(name) : undefined));
}

async function service() {
  // isTauriContext() looks for the Tauri globals
  (window as any).__TAURI_INTERNALS__ = {};
  const { default: LauncherService } = await import('../launcherService');
  return LauncherService.getInstance();
}

beforeEach(() => {
  localStorage.clear();
  vi.resetModules();
  invokeMock.mockReset().mockResolvedValue(undefined);
  openMock.mockReset();
});

describe('getModpackStatus for an imported modpack', () => {
  it('is installed (Play), not error (Repair), after Repair or Reinstall', async () => {
    invokeMock.mockImplementation((command: string) =>
      Promise.resolve(command === 'get_instance_metadata'
        ? JSON.stringify({ id: 'Fabulously_Optimized', version: '5.4.1' })
        : undefined));
    const svc = await service();
    await expect(svc.getModpackStatus('Fabulously_Optimized')).resolves.toBe('installed');
  });
});

describe('fetchModpackDetails for an imported modpack', () => {
  it('does not ask Supabase for an id that is not a catalog UUID', async () => {
    const { supabase } = await import('../supabaseClient');
    const fromSpy = vi.spyOn(supabase, 'from');
    const svc = await service();
    await expect(svc.fetchModpackDetails('Fabulously_Optimized')).resolves.toBeNull();
    expect(fromSpy).not.toHaveBeenCalled();
  });
});

describe('reinstallImportedModpack', () => {
  it('does nothing when the player closes the file picker', async () => {
    openMock.mockResolvedValue(null);
    const svc = await service();
    await expect(svc.reinstallImportedModpack('Fabulously_Optimized')).resolves.toBe(false);
    expect(invokeMock).not.toHaveBeenCalledWith('install_modpack_from_local_zip', expect.anything());
  });

  it('refuses the file of another modpack without installing anything', async () => {
    openMock.mockResolvedValue('C:\\packs\\other.mrpack');
    answerManifestWith('Other Pack');
    const svc = await service();
    await expect(svc.reinstallImportedModpack('Fabulously_Optimized')).rejects.toThrow('IMPORT_FILE_MISMATCH');
    expect(invokeMock).not.toHaveBeenCalledWith('install_modpack_from_local_zip', expect.anything());
  });

  it('reinstalls from the same file, resetting the instance', async () => {
    openMock.mockResolvedValue('C:\\packs\\fo.mrpack');
    answerManifestWith('Fabulously Optimized');
    const svc = await service();
    await expect(svc.reinstallImportedModpack('Fabulously_Optimized')).resolves.toBe(true);
    expect(invokeMock).toHaveBeenCalledWith('install_modpack_from_local_zip', expect.objectContaining({
      zipPath: 'C:\\packs\\fo.mrpack',
      forceCleanInstall: true,
      modpack: expect.objectContaining({ id: 'Fabulously_Optimized' }),
    }));
  });
});
