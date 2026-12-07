// Publishing guards: what is validated is what gets uploaded.
import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor, act, renderHook, cleanup } from '@testing-library/react';
import JSZip from 'jszip';
import { checkPackageLayout, overridesDir, prepareModpackZip } from '../../utils/modpackPackage';
import cases from '../../../src-tauri/tests/fixtures/package-cases.json';

vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (k: string) => k, i18n: { language: 'en' } }) }));
vi.mock('../../i18n', () => ({ default: { language: 'en', t: (k: string) => k } }));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: Object.assign(vi.fn(), toastMock) }));

const fake = vi.hoisted(() => ({
    validate: vi.fn(), upload: vi.fn(), invoke: vi.fn(),
    service: {
        canManageModpacks: vi.fn(), createModpack: vi.fn(), updateModpack: vi.fn(),
        createModpackFeatures: vi.fn(), parseManifestFromZip: vi.fn(),
    },
}));
vi.mock('../supabaseClient', () => {
    const chain: any = {};
    for (const m of ['select', 'eq', 'update', 'insert']) chain[m] = () => chain;
    chain.limit = async () => ({ data: [{ id: 'v' }], error: null });
    const auth = { getUser: async () => ({ data: { user: { id: 'u' } }, error: null }) };
    return { supabase: { from: () => chain, auth, functions: { invoke: fake.invoke } } };
});
vi.mock('../modpackManagementService', () => ({
    default: { getInstance: () => fake.service }, ModpackManagementService: { getInstance: () => fake.service },
}));
vi.mock('../authService', () => ({
    default: { getInstance: () => ({ ensureRolesFresh: vi.fn(), getDiscordAccount: async () => ({ isMember: true, lastSync: new Date().toISOString() }) }) },
}));
vi.mock('../r2UploadService', () => ({ default: { uploadToR2: fake.upload }, OfficialPublicationUnconfirmed: class extends Error {} }));
vi.mock('../../components/Modpacks/ModpackValidationDialog', () => ({
    ModpackValidationDialog: (p: any) => p.isOpen
        ? <button onClick={() => p.onContinue(new Map([['added.jar', new window.File(['x'], 'added.jar')]]))}>add-missing</button>
        : null,
}));

import { PublishModpackForm } from '../../components/Modpacks/PublishModpackForm';
import { useModpackValidation } from '../../hooks/useModpackValidation';
import ModpackValidationService from '../modpackValidationService';

const manifest = { name: 'Pack', version: '1.0.0', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47.4.0' };

beforeEach(() => {
    cleanup();
    vi.clearAllMocks();
    vi.restoreAllMocks();
    localStorage.setItem('publishModpackFormData', JSON.stringify({
        name: { en: 'Pack', es: 'Pack' }, shortDescription: { en: 'a', es: 'a' }, description: { en: 'a', es: 'a' },
        version: '1.0.0', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47.4.0', category: 'community',
        features: [], isComingSoon: false, allowCustomMods: true, allowCustomResourcepacks: true, customProtectedPaths: [],
    }));
    window.scrollTo = vi.fn() as any;
    URL.createObjectURL = vi.fn(() => 'blob:x');
    URL.revokeObjectURL = vi.fn();
    fake.service.canManageModpacks.mockResolvedValue({ role: 'user' });
    fake.service.createModpack.mockResolvedValue({ success: true, modpackId: 'id' });
    fake.service.updateModpack.mockResolvedValue({ success: true });
    fake.service.parseManifestFromZip.mockResolvedValue({ success: true, data: manifest });
    fake.upload.mockResolvedValue({ fileUrl: 'http://127.0.0.1:9/f', fileSize: 1 });
});

async function publish(zip: File, afterSelect: () => Promise<void>) {
    const { container } = render(<PublishModpackForm onNavigate={vi.fn()} />);
    await act(async () => {});
    fireEvent.change(container.querySelector('input[accept=".zip,.mrpack"]')!, { target: { files: [zip] } });
    await afterSelect();
    for (let i = 0; i < 4; i++) {
        const images = container.querySelectorAll<HTMLInputElement>('input[type="file"][accept="image/*"]');
        if (images.length) {
            for (const n of [0, 1]) fireEvent.change(images[n], { target: { files: [new window.File(['p'], `${n}.png`, { type: 'image/png' })] } });
            await act(async () => {});
        }
        fireEvent.click(screen.getByText('publishModpack.buttons.nextStep'));
    }
    await act(async () => { fireEvent.click(screen.getByText('publishModpack.buttons.publish')); });
}
const zipUploads = () => fake.upload.mock.calls.filter(c => c[2] === 'modpack').map(c => c[0] as File);

const answer = (success: boolean, extra: object = {}) => ({ success, modsWithoutUrl: [], modsInOverrides: [], ...extra });
const validation = () => vi.spyOn(ModpackValidationService.getInstance(), 'validateModpackZip');

describe('publishing', () => {
    it('cancels when the ZIP cannot be prepared, creating and uploading nothing', async () => {
        validation().mockResolvedValue(answer(true, { modsWithoutUrl: [{ fileName: 'added.jar' }] }) as any);
        await publish(new window.File(['not a zip'], 'pack.zip'), async () => {
            fireEvent.click(await screen.findByText('add-missing'));
        });
        await waitFor(() => expect(toastMock.error).toHaveBeenCalledWith('toast.zipOverridesFailed'));
        expect(fake.service.createModpack).not.toHaveBeenCalled();
        expect(fake.upload).not.toHaveBeenCalled();
        expect(toastMock.success).not.toHaveBeenCalled();
    });

    it.each([
        ['failed', () => Promise.resolve(answer(false, { error: 'corrupt' })), 'errors.validationRequired'],
        ['pending', () => new Promise(() => {}), 'errors.validationPending'],
    ])('is blocked while validation is %s', async (_name, result, message) => {
        validation().mockImplementation(result as any);
        await publish(new window.File(['x'], 'bad.zip'), async () => {});
        await waitFor(() => expect(toastMock.error).toHaveBeenCalledWith(message));
        expect(fake.service.createModpack).not.toHaveBeenCalled();
        expect(fake.upload).not.toHaveBeenCalled();
    });

    it.each([['valid', {}], ['plain', { isPlain: true }]])('uploads a %s package', async (_name, extra) => {
        validation().mockResolvedValue(answer(true, extra) as any);
        const file = new window.File(['x'], 'ok.zip');
        await publish(file, async () => {});
        await waitFor(() => expect(zipUploads()).toEqual([file]));
    });

    it('ignores the late answer of a previously selected file', async () => {
        let finishA!: (_v: any) => void;
        validation()
            .mockImplementationOnce(() => new Promise(r => { finishA = r; }))
            .mockResolvedValueOnce(answer(false, { error: 'B is invalid' }) as any);
        const parsed = vi.fn();
        const { result } = renderHook(() => useModpackValidation({ onManifestParsed: parsed }));
        let a!: Promise<boolean>;
        act(() => { a = result.current.validateAndParseManifest(new window.File(['a'], 'A.zip')); });
        await act(async () => {
            result.current.resetValidation();
            await result.current.validateAndParseManifest(new window.File(['b'], 'B.zip'));
        });
        await act(async () => { finishA(answer(true)); await a; });
        expect(result.current.validationStatus).toBe('invalid');
        expect(result.current.manifestParsed).toBe(false);
        expect(parsed).not.toHaveBeenCalled();
    });
});

describe('CurseForge references', () => {
    const run = async (files: Array<{ fileID: number; required: boolean }>) => {
        const service = ModpackValidationService.getInstance() as any;
        const manifest = { files };
        vi.spyOn(service, 'workerGetFileIds').mockResolvedValue(answer(true, { manifest, fileIds: files.map(f => f.fileID) }));
        vi.spyOn(service, 'workerValidateOverrides').mockImplementation(async (..._a: any[]) =>
            answer(true, { manifest, modsWithoutUrl: (_a[1] as any[]).filter(m => !m.downloadUrl) }));
        return service.validateModpackZip(new window.File(['x'], 'p.zip'));
    };
    const found = (...ids: number[]) => ({ data: { data: ids.map(id => ({ id, modId: id, fileName: `${id}.jar`, downloadUrl: 'u' })) }, error: null });
    const two = [{ fileID: 1, required: true }, { fileID: 2, required: true }];

    it.each([
        ['a failed batch', { data: null, error: new Error('503') }],
        ['an empty answer', found()],
        ['a partial answer', found(1)],
    ])('rejects %s', async (_name, reply) => {
        fake.invoke.mockResolvedValue(reply);
        const result = await run(two);
        expect(result.success).toBe(false);
        expect(result.error).toContain('UNVERIFIED_REFERENCES');
    });

    it('accepts every required reference, and a missing optional one', async () => {
        fake.invoke.mockResolvedValue(found(1));
        expect((await run([{ fileID: 1, required: true }, { fileID: 2, required: false }])).success).toBe(true);
    });

    it('does not ask the publisher for an optional file without download link', async () => {
        fake.invoke.mockResolvedValue({ data: { data: [{ id: 3, modId: 3, fileName: 'o.jar', downloadUrl: null }] }, error: null });
        expect((await run([{ fileID: 3, required: false }])).modsWithoutUrl).toEqual([]);
    });
});

describe('validation worker', () => {
    const ask = async (entries: Record<string, string>) => {
        const zip = new JSZip();
        for (const [path, content] of Object.entries(entries)) zip.file(path, content);
        const file = await zip.generateAsync({ type: 'uint8array' });
        const post = vi.spyOn(self, 'postMessage').mockImplementation(() => {});
        await import('../../workers/modpackValidationWorker');
        await (self.onmessage as any)({ data: { file, modsInfo: [{ id: 1, fileName: 'a.jar', downloadUrl: null }] } });
        return post.mock.calls[0][0] as any;
    };
    const manifest = (overrides: string) => JSON.stringify({
        manifestType: 'minecraftModpack', manifestVersion: 1, name: 'p', version: '1', overrides,
        files: [{ projectID: 1, fileID: 1, required: true }],
        minecraft: { version: '1.20.1', modLoaders: [{ id: 'forge-47', primary: true }] },
    });

    it('looks in the declared overrides folder', async () => {
        const reply = await ask({ 'manifest.json': manifest('custom'), 'custom/mods/a.jar': 'x' });
        expect(reply.modsInOverrides).toEqual(['a.jar']);
    });
    it('treats a ZIP without manifest as a plain package', async () => {
        expect(await ask({ 'mods/private.jar': 'x' })).toMatchObject({ success: true, isPlain: true });
    });
    it.each([
        ['a wrapped plain ZIP', { 'Pack/mods/a.jar': 'x' }],
        ['wrong overrides', { 'manifest.json': manifest('custom'), 'overrides/mods/a.jar': 'x' }],
        ['an invalid manifest', { 'manifest.json': '{ nope', 'overrides/mods/a.jar': 'x' }],
        ['a manifest without file list', { 'manifest.json': '{}' }],
    ])('rejects %s', async (_name, entries) => {
        expect((await ask(entries as Record<string, string>)).success).toBe(false);
    });
});

// The same cases run against the installer in src-tauri/src/modpack/layout.rs
describe('shared package cases', () => {
    it.each(cases.map(item => [item.name, item] as const))('%s', async (_name, item) => {
        const zip = new JSZip();
        for (const [path, content] of Object.entries(item.files)) zip.file(path, content as string);
        const file = await zip.generateAsync({ type: 'uint8array' });
        const post = vi.spyOn(self, 'postMessage').mockImplementation(() => {});
        await import('../../workers/modpackValidationWorker');
        await (self.onmessage as any)({ data: { file, getFileIds: true } });
        const reply = post.mock.calls[0][0] as any;
        expect(reply.success, reply.error).toBe(item.ok);
    });
});

describe('package layout rules', () => {
    // Mirrors the cases of src-tauri/src/modpack/layout.rs
    it.each([
        [['mods/a.jar', 'config/a.toml', 'options.txt', 'minecraftinstance.json', 'lkpiece_mapa/x.dat']],
        [['config/a.toml']], [['mods/a.jar', 'extra/readme.txt']], [['mods/a.jar', 'forge-installer.jar']],
    ])('accepts the plain ZIP %j', (files) => expect(checkPackageLayout(files, 'plain')).toBeNull());
    it.each([
        [['Pack/mods/a.jar', 'Pack/config/a.toml']], [['Pack/config/a.toml']], [['Pack/mods/a.jar', 'readme.txt']],
        [['MyMods/a.jar']], [['a.jar']], [['Pack/manifest.json', 'Pack/overrides/mods/a.jar']], [['overrides/mods/a.jar']],
    ])('refuses the plain ZIP %j', (files) => expect(checkPackageLayout(files, 'plain')).not.toBeNull());
    it('applies the manifest rules', () => {
        expect(checkPackageLayout(['manifest.json', 'modlist.html'], 'curseforge')).toBeNull();
        expect(checkPackageLayout(['custom/mods/a.jar', 'server-overrides/mods/s.jar'], 'curseforge', 'custom')).toBeNull();
        expect(checkPackageLayout(['manifest.json', 'mods/a.jar'], 'curseforge')).not.toBeNull();
        expect(checkPackageLayout(['overrides/config/a.toml'], 'curseforge', 'custom')).not.toBeNull();
        expect(overridesDir({ overrides: '../x' })).toBe('overrides');
    });
});

describe('package preparation', () => {
    it('adds private mods to the declared folder', async () => {
        // jsdom's File has no arrayBuffer that JSZip accepts: hand it the bytes directly
        const held = (name: string, bytes: Uint8Array) => ({ name, arrayBuffer: async () => bytes }) as unknown as File;
        const source = new JSZip();
        source.file('manifest.json', JSON.stringify({ overrides: 'custom' }));
        source.file('custom/config/a', '1');
        const original = held('pack.zip', await source.generateAsync({ type: 'uint8array' }));

        const prepared = await prepareModpackZip(original, [held('private.jar', new Uint8Array([1]))]);

        const zip = await JSZip.loadAsync(prepared);
        expect(zip.file('custom/mods/private.jar')).not.toBeNull();
        expect(zip.file('overrides/mods/private.jar')).toBeNull();
    });
    it('returns the selected file untouched when nothing was added, and throws on a broken one', async () => {
        const file = new window.File(['garbage'], 'p.zip');
        expect(await prepareModpackZip(file)).toBe(file);
        await expect(prepareModpackZip(file, [new window.File(['x'], 'a.jar')])).rejects.toThrow();
    });
});
