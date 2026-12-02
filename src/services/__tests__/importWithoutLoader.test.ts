import { describe, it, expect, beforeEach, vi } from 'vitest';
import { importedModloader } from '../../utils/importedModpack';
import { matchImportError } from '../../utils/knownErrors';

const invokeMock = vi.fn();

vi.mock('@tauri-apps/api/core', () => ({ invoke: (...args: unknown[]) => invokeMock(...args) }));
vi.mock('@tauri-apps/api/event', () => ({ listen: vi.fn(() => Promise.resolve(() => {})) }));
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

describe('importedModloader', () => {
  it('reads the loader of a Modrinth manifest', () => {
    expect(importedModloader({ dependencies: { minecraft: '1.21.1', 'fabric-loader': '0.16.14' } }, true))
      .toEqual({ loader: 'fabric', version: '0.16.14' });
  });

  it('takes the primary CurseForge loader, keeping the whole version', () => {
    const manifest = { minecraft: { modLoaders: [{ id: 'forge-47.4.2' }, { id: 'neoforge-21.1.1-beta', primary: true }] } };
    expect(importedModloader(manifest, false)).toEqual({ loader: 'neoforge', version: '21.1.1-beta' });
  });

  it('does not invent one', () => {
    expect(importedModloader({ dependencies: { minecraft: '1.21.1' } }, true)).toBeNull();
    expect(importedModloader({ minecraft: { version: '1.21.1', modLoaders: [] } }, false)).toBeNull();
    expect(importedModloader({ minecraft: { modLoaders: [{ id: 'forge' }] } }, false)).toBeNull();
  });
});

describe('importing a modpack without a modloader', () => {
  beforeEach(() => {
    localStorage.clear();
    invokeMock.mockReset().mockImplementation((command: string) => Promise.resolve(command === 'read_modpack_manifest'
      ? { isModrinth: true, manifest: JSON.stringify({ name: 'Vanilla', dependencies: { minecraft: '1.21.1' } }), overrideFiles: [] }
      : undefined));
  });

  it('fails with a message the player understands, before installing anything', async () => {
    (window as any).__TAURI_INTERNALS__ = {};
    const { default: LauncherService } = await import('../launcherService');

    const error = await LauncherService.getInstance().installModpackFromZip('/vanilla.mrpack').catch((e: Error) => e);

    expect(matchImportError((error as Error).message)?.id).toBe('import_no_modloader');
    expect(invokeMock).not.toHaveBeenCalledWith('install_modpack_from_local_zip', expect.anything());
  });
});
