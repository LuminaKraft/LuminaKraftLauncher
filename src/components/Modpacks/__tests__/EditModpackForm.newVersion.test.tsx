// The new-version form with the real validation hook, service and worker rules.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import JSZip from 'jszip';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (k: string) => k, i18n: { language: 'en' } }) }));
vi.mock('../../../i18n', () => ({ default: { language: 'en', t: (k: string) => k } }));
vi.mock('react-hot-toast', () => ({
  default: Object.assign(vi.fn(), { success: vi.fn(), error: vi.fn(), loading: vi.fn(() => 'toast-id'), dismiss: vi.fn() }),
}));

const { service, uploadToR2 } = vi.hoisted(() => ({
  uploadToR2: vi.fn(),
  service: {
    getModpackFeatures: vi.fn(), getModpackImages: vi.fn(), getModpackVersions: vi.fn(),
    parseManifestFromZip: vi.fn(), updateModpack: vi.fn(),
  },
}));
vi.mock('../../../services/modpackManagementService', () => ({ default: { getInstance: () => service } }));
vi.mock('../../../services/authService', () => ({ default: { getInstance: () => ({ ensureRolesFresh: vi.fn() }) } }));
vi.mock('../../../services/r2UploadService', () => ({
  default: { uploadToR2 }, OfficialPublicationUnconfirmed: class extends Error {},
}));
vi.mock('../../../services/supabaseClient', () => {
  const row = { name_i18n: { en: 'Pack', es: 'Pack' }, category: 'official', version: '1.0.3' };
  const chain: Record<string, unknown> = {};
  chain.select = () => chain;
  chain.eq = () => chain;
  chain.single = async () => ({ data: row, error: null });
  const auth = { onAuthStateChange: () => ({ data: { subscription: { unsubscribe: () => {} } } }) };
  return { supabase: { from: () => chain, auth, functions: { invoke: vi.fn() } } };
});

import { EditModpackForm } from '../EditModpackForm';

const bytes = (file: Blob) => new Promise<Uint8Array>((resolve) => {
  const reader = new FileReader();
  reader.onload = () => resolve(new Uint8Array(reader.result as ArrayBuffer));
  reader.readAsArrayBuffer(file);
});

// jsdom has no Worker: run the real worker module in this thread, one message at a time
let queue: Promise<unknown> = Promise.resolve();
class InlineWorker {
  onmessage: ((_e: { data: unknown }) => void) | null = null;
  onerror = null;
  postMessage(data: { file: File }) {
    queue = queue.then(async () => {
      await import('../../../workers/modpackValidationWorker');
      const post = vi.spyOn(self, 'postMessage').mockImplementation((reply) => this.onmessage?.({ data: reply }));
      await (self.onmessage as any)({ data: { ...data, file: await bytes(data.file) } });
      post.mockRestore();
    });
  }
  terminate() {}
}

async function zip(name: string, entries: Record<string, string>) {
  const archive = new JSZip();
  for (const [path, content] of Object.entries(entries)) archive.file(path, content);
  return new File([await archive.generateAsync({ type: 'arraybuffer' })], name);
}
const plain = () => zip('plain.zip', { 'mods/a.jar': 'x', 'config/a.toml': 'y', 'minecraftinstance.json': '{}' });
const curseforge = () => zip('curseforge.zip', {
  'manifest.json': JSON.stringify({
    manifestType: 'minecraftModpack', manifestVersion: 1, name: 'p', version: '2.0.0', overrides: 'overrides', files: [],
    minecraft: { version: '1.20.1', modLoaders: [{ id: 'forge-47.4.0', primary: true }] },
  }),
  'overrides/mods/a.jar': 'x',
});
const modrinth = () => zip('modrinth.mrpack', {
  'modrinth.index.json': JSON.stringify({
    formatVersion: 1, game: 'minecraft', versionId: '3.0.0', name: 'p', files: [],
    dependencies: { minecraft: '1.20.1', 'fabric-loader': '0.16.0' },
  }),
  'overrides/mods/a.jar': 'x',
});
const wrapped = () => zip('wrapped.zip', { 'Pack/mods/a.jar': 'x' });

const publishButton = () => screen.queryByRole('button', { name: 'editModpack.versions.publishVersion' });
const versionInput = () => screen.getByPlaceholderText('editModpack.versions.versionPlaceholder');

async function openVersions() {
  localStorage.setItem('editModpackFormModpackId', 'pack-1');
  localStorage.setItem('editModpackFormTab', 'versions');
  const { container } = render(<EditModpackForm modpackId="pack-1" />);
  await screen.findByText('editModpack.versions.uploadNewVersion');
  return async (file: File) => {
    fireEvent.change(container.querySelector('#zip-upload')!, { target: { files: [file] } });
    await waitFor(() => expect(screen.queryByText('editModpack.versions.validating')).toBeNull());
  };
}
const ready = () => waitFor(() => expect(publishButton()).not.toBeNull());
const rejected = () => screen.findByRole('alert');

describe('EditModpackForm: new version from a ZIP', () => {
  beforeEach(async () => {
    vi.stubGlobal('Worker', InlineWorker);
    vi.mocked(invoke).mockResolvedValue([]);
    uploadToR2.mockReset().mockResolvedValue({ fileUrl: 'http://127.0.0.1:9/f', fileSize: 1 });
    service.getModpackFeatures.mockResolvedValue({ success: true, data: [] });
    service.getModpackImages.mockResolvedValue({ success: true, data: [] });
    service.getModpackVersions.mockResolvedValue({ success: true, data: [] });
    const { ModpackManagementService } = await vi.importActual<any>('../../../services/modpackManagementService');
    const real = ModpackManagementService.getInstance();
    service.parseManifestFromZip.mockImplementation(async (file: File) => real.parseManifestFromZip(await bytes(file)));
  });

  it('shows the form for a plain ZIP and publishes the version typed by hand', async () => {
    const select = await openVersions();
    const file = await plain();
    await select(file);
    await ready();
    expect(versionInput()).toHaveValue('');
    expect(publishButton()).toBeDisabled();

    fireEvent.change(versionInput(), { target: { value: '1.0.4' } });
    fireEvent.click(publishButton()!);
    await waitFor(() => expect(uploadToR2).toHaveBeenCalledWith(
      file, 'pack-1', 'modpack', expect.any(Function), undefined,
      expect.objectContaining({ version: '1.0.4' }),
    ));
  });

  it.each([['CurseForge', curseforge, '2.0.0'], ['Modrinth', modrinth, '3.0.0']])(
    'shows the form for a %s package with its version filled in', async (_name, make, version) => {
      const select = await openVersions();
      await select(await make());
      await ready();
      expect(versionInput()).toHaveValue(version);
      expect(screen.queryByRole('alert')).toBeNull();
    });

  it.each([
    ['a folder-wrapped ZIP', wrapped, 'errors.invalidPackage'],
    ['a file that is not a ZIP', async () => new File(['garbage'], 'broken.zip'), 'errors.failedValidateModpack'],
    ['a broken manifest', () => zip('bad.zip', { 'manifest.json': '{ nope' }), 'errors.failedValidateModpack'],
  ])('keeps the reason on screen and offers no publishing for %s', async (_name, make, reason) => {
    const select = await openVersions();
    await select(await make());
    expect(await rejected()).toHaveTextContent(reason);
    expect(publishButton()).toBeNull();
  });

  it('keeps nothing from the previously selected ZIP', async () => {
    const select = await openVersions();
    await select(await curseforge());
    await ready();

    await select(await plain());
    await ready();
    expect(versionInput()).toHaveValue('');

    await select(await wrapped());
    await rejected();
    expect(publishButton()).toBeNull();

    await select(await plain());
    await ready();
    expect(screen.queryByRole('alert')).toBeNull();
  });
});
