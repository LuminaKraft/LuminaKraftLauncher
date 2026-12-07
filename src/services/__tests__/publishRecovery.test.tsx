// FASE 02 (AUD-008, 011, 012, 020): the real forms and services against a stateful fake backend.
import { Buffer } from 'node:buffer';
import { webcrypto } from 'node:crypto';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { act, cleanup, fireEvent, render, screen } from '@testing-library/react';

vi.mock('@tauri-apps/api/core', () => ({ invoke: vi.fn(async () => []) }));
vi.mock('react-i18next', () => ({ useTranslation: () => ({ t: (k: string) => k, i18n: { language: 'en' } }) }));
vi.mock('../../i18n', () => ({ default: { language: 'en', t: (k: string) => k } }));
const toastMock = vi.hoisted(() => ({ success: vi.fn(), error: vi.fn(), loading: vi.fn(() => 'toast'), plain: vi.fn() }));
vi.mock('react-hot-toast', () => ({ default: Object.assign(toastMock.plain, toastMock) }));
vi.mock('../supabaseClient', async () => {
    const fake = await import('./fakeBackend');
    return { supabase: fake.supabase, supabaseUrl: fake.ORIGIN };
});
vi.mock('../authService', () => ({
    default: { getInstance: () => ({ ensureRolesFresh: vi.fn(), getDiscordAccount: async () => ({ isMember: true, lastSync: new Date().toISOString() }) }) },
}));
vi.mock('../../components/Modpacks/ModpackValidationDialog', () => ({ ModpackValidationDialog: () => null }));

import { db, fakeFetch, ORIGIN, type Mode } from './fakeBackend';
import { PublishModpackForm } from '../../components/Modpacks/PublishModpackForm';
import { EditModpackForm } from '../../components/Modpacks/EditModpackForm';
import ModpackValidationService from '../modpackValidationService';
import ModpackManagementService from '../modpackManagementService';
import R2UploadService from '../r2UploadService';
import { publishVersion } from '../../utils/publishVersion';

vi.setConfig({ testTimeout: 30_000 });

// The file's own arrayBuffer is missing or, on Node 20, of a realm that crypto.subtle rejects
window.Blob.prototype.arrayBuffer = function () {
    return new Promise<ArrayBuffer>((resolve) => {
        const reader = new FileReader();
        reader.onload = () => {
            const copy = Buffer.alloc((reader.result as ArrayBuffer).byteLength);
            copy.set(new Uint8Array(reader.result as ArrayBuffer));
            resolve(copy.buffer as ArrayBuffer);
        };
        reader.readAsArrayBuffer(this);
    });
};

const service = ModpackManagementService.getInstance();
const feature = { title: { en: 'f', es: 'f' }, description: { en: '', es: '' }, icon: '' };
const file = (content: string, name: string, type = 'image/png') => new window.File([content], name, { type });
const messages = () => toastMock.error.mock.calls.map(call => call[0]);
// The test localStorage cannot be enumerated: look at everything written to it
const written = () => vi.mocked(localStorage.setItem).mock.calls;
const draftKeys = () => [...new Set(written().map(call => call[0]))]
    .filter(key => key.startsWith('publishModpackDraft:') && localStorage.getItem(key) !== null);

function setUp(category = 'community', features: object[] = [feature]) {
    // Only administrators and partners may publish today, community packs included
    db.reset(category === 'partner' ? 'partner' : 'admin');
    localStorage.clear();
    localStorage.setItem('publishModpackFormData', JSON.stringify({
        name: { en: 'Pack', es: 'Pack' }, shortDescription: { en: 'a', es: 'a' }, description: { en: 'a', es: 'a' },
        version: '1.0.0', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47.4.0', category,
        features, isComingSoon: false, allowCustomMods: false, allowCustomResourcepacks: true, customProtectedPaths: ['config/a'],
    }));
}

beforeEach(() => {
    cleanup();
    vi.clearAllMocks();
    vi.restoreAllMocks();
    service.clearCache();
    vi.stubGlobal('crypto', webcrypto);
    vi.stubGlobal('fetch', fakeFetch);
    window.scrollTo = vi.fn() as any;
    URL.createObjectURL = vi.fn(() => 'blob:x');
    URL.revokeObjectURL = vi.fn();
    vi.spyOn(console, 'error').mockImplementation(() => {});
    vi.spyOn(console, 'warn').mockImplementation(() => {});
    vi.spyOn(console, 'log').mockImplementation(() => {});
    vi.spyOn(ModpackValidationService.getInstance(), 'validateModpackZip')
        .mockResolvedValue({ success: true, modsWithoutUrl: [], modsInOverrides: [] } as any);
    vi.spyOn(service, 'parseManifestFromZip').mockResolvedValue({
        success: true,
        data: { name: 'Pack', version: '1.0.0', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47.4.0' },
    } as any);
    setUp();
});
// A published form clears its saved data 500 ms later: that must not happen during the next test
const delayed: Array<ReturnType<typeof setTimeout>> = [];
const realSetTimeout = globalThis.setTimeout;
beforeEach(() => {
    vi.spyOn(globalThis, 'setTimeout').mockImplementation(((run: () => void, ms?: number) => {
        const timer = realSetTimeout(run, ms);
        if (ms === 500) delayed.push(timer);
        return timer;
    }) as typeof setTimeout);
});
afterEach(() => {
    delayed.splice(0).forEach(clearTimeout);
    vi.unstubAllGlobals();
});

// ---------------------------------------------------------------- publishing

const settle = async () => { for (let i = 0; i < 4; i++) await act(async () => { await new Promise(r => setTimeout(r, 1)); }); };

/** Presses publish and waits for the outcome message */
async function press() {
    const outcomes = () => toastMock.error.mock.calls.length + toastMock.success.mock.calls.length;
    const before = outcomes();
    await act(async () => { fireEvent.click(screen.getByText('publishModpack.buttons.publish')); });
    await vi.waitFor(() => expect(outcomes()).toBeGreaterThan(before), { timeout: 15_000 });
    await settle();
}

interface Files { zip?: string; logo?: string; shot?: string }

async function choose(container: HTMLElement, selector: string, index: number, chosen: File) {
    const input = container.querySelectorAll<HTMLInputElement>(selector)[index];
    fireEvent.change(input, { target: { files: [chosen] } });
    await settle();
}

async function open({ zip = 'zip-1', logo = 'logo-1', shot = 'shot-1' }: Files = {}) {
    localStorage.removeItem('publishModpackFormStep');
    const view = render(<PublishModpackForm onNavigate={vi.fn()} />);
    await settle();
    await choose(view.container, 'input[accept=".zip,.mrpack"]', 0, file(zip, 'pack.zip', 'application/zip'));
    // Reopening on a draft: let the delayed name check answer before moving on
    if (draftKeys().length) await act(async () => { await new Promise(r => setTimeout(r, 700)); });
    for (let i = 0; i < 8 && screen.queryByText('publishModpack.buttons.nextStep'); i++) {
        if (view.container.querySelector('input[type="file"][accept="image/*"]')) {
            const images = 'input[type="file"][accept="image/*"]';
            await choose(view.container, images, 0, file(logo, 'logo.png'));
            await choose(view.container, images, 1, file('banner', 'banner.png'));
            await choose(view.container, images, 2, file(shot, 'shot.png'));
        }
        fireEvent.click(screen.getByText('publishModpack.buttons.nextStep'));
        await settle();
    }
    return view;
}

function expectPublishedOnce() {
    expect(toastMock.success).toHaveBeenCalledWith('publishModpack.messages.published');
    expect(db.rows('modpacks')).toHaveLength(1);
    expect(db.rows('modpacks')[0]).toMatchObject({ upload_status: 'completed', is_active: false, allow_custom_mods: false, custom_protected_paths: ['config/a'] });
    expect(db.rows('modpacks')[0].logo_url).toBeTruthy();
    expect(db.rows('modpacks')[0].banner_url).toBeTruthy();
    expect(db.rows('modpack_versions')).toHaveLength(1);
    expect(db.rows('modpack_images')).toHaveLength(1);
    expect(db.rows('modpack_features')).toHaveLength(1);
    expect(draftKeys()).toEqual([]);
}

const finalWrite = (patch: any) => Object.keys(patch).join() === 'is_active';
const STAGES: Array<[string, Mode, ((_p: any) => boolean)?]> = [
    ['presign:logo', 'error'], ['put:logo', 'error'], ['register:logo', 'refused'], ['put:banner', 'error'],
    ['register:banner', 'refused'], ['put:screenshot', 'error'], ['register:screenshot', 'refused'],
    ['modpack_features.insert', 'error'], ['presign:modpack', 'error'], ['put:modpack', 'error'],
    ['register:modpack', 'refused'], ['modpacks.update', 'zero', finalWrite],
];

describe.each(['community', 'partner', 'official'])('publishing a %s modpack', (category) => {
    beforeEach(() => setUp(category));

    it('writes each thing once and stores no token', async () => {
        await open();
        await press();
        expectPublishedOnce();
        expect(db.rows('modpacks')[0].category).toBe(category);
        expect(written().some(call => call[0] === `publishModpackDraft:u:pack`)).toBe(true);
        expect(JSON.stringify(written())).not.toContain('secret-session-token');
    });

    it.each(STAGES)('a failure at %s is not announced as published, and retrying completes the same record', async (at, mode, when) => {
        // The final write only finds is_active already false; make it genuinely unwritten
        if (when) db.fail('modpacks.select', 'error', Infinity, () => db.log.includes('modpacks.update'));
        db.fail(at, mode, Infinity, when);
        await open();
        await press();
        expect(toastMock.success).not.toHaveBeenCalled();
        expect(messages()[0]).toMatch(/publishModpack\.messages\.(incomplete|unconfirmed)/);
        const id = db.rows('modpacks')[0].id;
        expect(draftKeys()).toHaveLength(1);

        db.faults = [];
        await press();
        expectPublishedOnce();
        expect(db.rows('modpacks')[0].id).toBe(id);
    });
});

it('still refuses to publish for a plain user', async () => {
    db.rows('users')[0].role = 'user';
    expect((await service.canManageModpacks()).canManage).toBe(false);
    const result = await service.createModpack({ slug: 'n', category: 'community', name: {}, shortDescription: {}, description: {}, version: '1', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47' });
    expect(result.success).toBe(false);
    expect(db.log).toEqual([]);
});

it('still blocks the name of a modpack that is not its own draft', async () => {
    db.add('modpacks', { slug: 'pack', author_id: 'other', category: 'community' });
    const view = render(<PublishModpackForm onNavigate={vi.fn()} />);
    await act(async () => { await new Promise(r => setTimeout(r, 700)); });
    for (let i = 0; i < 4 && screen.queryByText('publishModpack.buttons.nextStep'); i++) {
        fireEvent.click(screen.getByText('publishModpack.buttons.nextStep'));
        await settle();
    }
    expect(view.queryByText('publishModpack.buttons.publish')).toBeNull();
});

describe('answers lost after a successful write', () => {
    it.each(['register:logo', 'register:banner', 'register:screenshot', 'register:modpack', 'modpack_features.insert'])(
        'is recognised at %s without writing it twice', async (at) => {
            db.fail(at, 'lost', 1);
            await open();
            await press();
            expectPublishedOnce();
        });

    it('is recognised for an official ZIP', async () => {
        setUp('official');
        db.fail('register:modpack', 'lost', 1);
        await open();
        await press();
        expectPublishedOnce();
    });

    it('when creating the record, the retry finds it instead of creating another', async () => {
        db.fail('modpacks.insert', 'lost', 1);
        await open();
        await press();
        expect(toastMock.success).not.toHaveBeenCalled();
        await press();
        expectPublishedOnce();
    });
});

describe('resuming a draft', () => {
    async function interrupted(category = 'community', at = 'put:modpack') {
        setUp(category);
        db.fail(at, 'error');
        const view = await open();
        await press();
        db.faults = [];
        db.log = [];
        toastMock.error.mockClear();
        return view;
    }

    it('starts over when the draft was deleted elsewhere', async () => {
        await interrupted();
        const old = db.rows('modpacks')[0].id;
        for (const table of ['modpacks', 'modpack_images', 'modpack_features']) db.tables[table] = [];
        await press();
        expectPublishedOnce();
        expect(db.rows('modpacks')[0].id).not.toBe(old);
    });

    it.each([['published', { is_active: true }], ['dated', { published_at: '2026-01-01' }], ['given to someone else', { author_id: 'other' }], ['recategorised', { category: 'partner' }]])(
        'does not touch a draft that was %s', async (_name, change) => {
            await interrupted();
            Object.assign(db.rows('modpacks')[0], change);
            await press();
            expect(messages()).toEqual(['publishModpack.messages.draftChanged']);
            expect(db.log).toEqual([]);
        });

    it.each(['modpacks.select', 'modpack_versions.select', 'modpack_images.select'])(
        'writes nothing when %s cannot be checked', async (at) => {
            await interrupted();
            db.fail(at, 'error');
            await press();
            expect(messages()).toEqual(['publishModpack.messages.draftUnverified']);
            expect(db.log).toEqual([]);
        });

    it('never reuses the draft of another account', async () => {
        await interrupted();
        const before = JSON.stringify(db.rows('modpacks'));
        db.userId = 'other';
        await press();
        expect(toastMock.success).not.toHaveBeenCalled();
        expect(messages()[0]).toBe('publishModpack.messages.createError');
        expect(JSON.stringify(db.rows('modpacks'))).toBe(before);
        expect(db.log).toEqual(['modpacks.insert']);
    });

    it('does not send again what the server already has', async () => {
        await interrupted();
        await press();
        expect(db.log.filter(entry => entry.startsWith('put:'))).toEqual(['put:modpack']);
        expectPublishedOnce();
    });

    it('sends a file again if the server no longer points at it', async () => {
        await interrupted();
        db.rows('modpacks')[0].logo_url = `${ORIGIN}/someone-else.png`;
        await press();
        expect(db.log).toContain('put:logo');
        expectPublishedOnce();
    });

    it('uploads changed images and reports the screenshot left over, deleting nothing', async () => {
        const view = await interrupted();
        const logo = db.rows('modpacks')[0].logo_url;
        view.unmount();
        await open({ logo: 'logo-2', shot: 'shot-2' });
        await press();
        expect(db.rows('modpacks')[0].logo_url).not.toBe(logo);
        expect(db.rows('modpack_images')).toHaveLength(2);
        expect(db.deletedFiles).toEqual([]);
        expect(toastMock.plain).toHaveBeenCalledWith('publishModpack.messages.leftoverScreenshots', expect.anything());
    });

    const stopAtTheEnd = async (category: string) => {
        setUp(category);
        db.fail('modpacks.update', 'zero', Infinity, finalWrite);
        db.fail('modpacks.select', 'error', Infinity, () => db.log.includes('modpacks.update'));
        const view = await open();
        await press();
        db.faults = [];
        db.log = [];
        toastMock.error.mockClear();
        view.unmount();
    };

    it('replaces a changed community ZIP in the same version', async () => {
        await stopAtTheEnd('community');
        const url = db.rows('modpack_versions')[0].file_url;
        await open({ zip: 'zip-2' });
        await press();
        expect(db.rows('modpack_versions')[0].file_url).not.toBe(url);
        expectPublishedOnce();
    });

    it('refuses to replace a confirmed official ZIP', async () => {
        await stopAtTheEnd('official');
        const row = { ...db.rows('modpack_versions')[0] };
        await open({ zip: 'zip-2' });
        await press();
        expect(messages()).toEqual(['publishModpack.messages.incomplete']);
        expect(db.log).not.toContain('put:modpack');
        expect(db.rows('modpack_versions')).toEqual([row]);
    });

    it('does not add a second version number to the draft', async () => {
        await stopAtTheEnd('community');
        const data = JSON.parse(localStorage.getItem('publishModpackFormData')!);
        localStorage.setItem('publishModpackFormData', JSON.stringify({ ...data, version: '1.1.0' }));
        vi.mocked(service.parseManifestFromZip).mockResolvedValue({
            success: true,
            data: { name: 'Pack', version: '1.1.0', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47.4.0' },
        } as any);
        await open();
        await press();
        expect(messages()).toEqual(['publishModpack.messages.draftVersionLocked']);
        expect(db.rows('modpack_versions')).toHaveLength(1);
    });
});

// ---------------------------------------------------------------- services

function pack(over: Record<string, unknown> = {}) {
    return db.add('modpacks', {
        id: 'id', slug: 'pack', author_id: 'u', category: 'community', partner_id: null, version: '1.0.0',
        name_i18n: { en: 'P', es: 'P' }, is_active: true, published_at: 'x', upload_status: 'completed',
        logo_url: `${ORIGIN}/r2/logo.png`, banner_url: null, allow_custom_mods: true, allow_custom_resourcepacks: true, ...over,
    });
}
const oldFeature = () => db.add('modpack_features', { id: 'old', modpack_id: 'id', title_i18n: { en: 'a', es: 'a' }, description_i18n: { en: '', es: '' }, icon: '' });
const featureNames = () => db.rows('modpack_features').map(row => row.title_i18n.en);

describe('features', () => {
    beforeEach(() => { pack(); oldFeature(); });
    const replace = () => service.replaceModpackFeatures('id', [feature]);

    it.each(['error', 'zero', 'throw'] as Mode[])('keeps the previous ones when the insert answers %s', async (mode) => {
        db.fail('modpack_features.insert', mode);
        expect(await replace()).not.toBe('done');
        expect(featureNames()).toEqual(['a']);
    });

    it.each(['error', 'zero'] as Mode[])('takes back the new ones when removing the old answers %s once', async (mode) => {
        db.fail('modpack_features.delete', mode, 1);
        expect(await replace()).toBe('failed');
        expect(featureNames()).toEqual(['a']);
    });

    it('reports partial when removing keeps failing, and the next save leaves no duplicates', async () => {
        db.fail('modpack_features.delete', 'error');
        expect(await replace()).toBe('partial');
        expect(featureNames()).toContain('a');
        db.faults = [];
        expect(await replace()).toBe('done');
        expect(featureNames()).toEqual(['f']);
    });

    it('reports unconfirmed when the result cannot be read', async () => {
        db.fail('modpack_features.select', 'error', Infinity, () => db.log.includes('modpack_features.insert'));
        expect(await replace()).toBe('unconfirmed');
        expect(featureNames()).toContain('a');
    });

    it('saving the same list twice does not duplicate it', async () => {
        expect(await replace()).toBe('done');
        expect(await replace()).toBe('done');
        expect(featureNames()).toEqual(['f']);
    });
});

describe('modpack writes', () => {
    beforeEach(() => { pack(); });

    it('AUD-020: an update that matches no row is a failure', async () => {
        db.fail('modpacks.update', 'zero');
        expect(await service.updateModpack('id', { serverIp: 'x' })).toEqual({ success: false, error: 'No modpack row was updated' });
    });

    it('recognises a write whose answer was lost', async () => {
        db.fail('modpacks.update', 'lost');
        expect(await service.updateModpack('id', { serverIp: 'x' })).toEqual({ success: true });
    });

    it('says unconfirmed when it cannot read back', async () => {
        db.fail('modpacks.update', 'lost');
        db.fail('modpacks.select', 'error', Infinity, () => db.log.includes('modpacks.update'));
        expect(await service.updateModpack('id', { serverIp: 'x' })).toMatchObject({ success: false, unconfirmed: true });
    });

    it('writes the primary colour', async () => {
        await service.updateModpack('id', { primaryColor: '#ff0000' });
        expect(db.rows('modpacks')[0].primary_color).toBe('#ff0000');
    });

    it('creating inserts no version row without a file', async () => {
        db.reset('admin');
        const result = await service.createModpack({ slug: 'n', category: 'community', name: {}, shortDescription: {}, description: {}, version: '1.0.0', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47' } as any);
        expect(result.success).toBe(true);
        expect(db.log).toEqual(['modpacks.insert']);
    });

    it.each([['owner', 'u', 'user', true], ['admin', 'other', 'admin', true], ['partner colleague', 'other', 'partner', true], ['stranger', 'other', 'user', false]])(
        'keeps the edit permission of the %s', async (_name, author, role, allowed) => {
            db.reset(role as string);
            pack({ author_id: author, category: role === 'partner' ? 'partner' : 'community', partner_id: role === 'partner' ? 'p1' : null });
            expect((await service.verifyModpackOwnership('id')).hasPermission).toBe(allowed);
        });
});

describe('deleting a modpack', () => {
    beforeEach(() => {
        pack();
        db.add('modpack_versions', { modpack_id: 'id', version: '1.0.0', file_path: 'zip', file_url: 'zip' });
    });
    const row = () => db.rows('modpacks')[0];

    it('removes it', async () => {
        expect(await service.deleteModpack('id')).toEqual({ success: true });
        expect(db.rows('modpacks')).toEqual([]);
    });

    it('touches no file when it cannot even be hidden', async () => {
        db.fail('modpacks.update', 'zero');
        expect((await service.deleteModpack('id')).success).toBe(false);
        expect(db.deletedFiles).toEqual([]);
        expect(row().is_active).toBe(true);
    });

    it('shows it again when nothing was removed', async () => {
        db.fail('delete-files', 'refused');
        db.fail('modpacks.delete', 'error');
        expect(await service.deleteModpack('id')).toMatchObject({ success: false, hidden: false });
        expect(row().is_active).toBe(true);
    });

    it.each(['error', 'zero'] as Mode[])('says it stays hidden when its images are gone and the row answers %s', async (mode) => {
        db.fail('modpacks.delete', mode);
        expect(await service.deleteModpack('id')).toMatchObject({ success: false, hidden: true, imagesRemoved: true });
        expect(row().is_active).toBe(false);
    });

    it('says it stays hidden when showing it again fails too', async () => {
        db.fail('delete-files', 'refused');
        db.fail('modpacks.delete', 'error');
        db.fail('modpacks.update', 'error', Infinity, patch => patch.is_active === true);
        expect(await service.deleteModpack('id')).toMatchObject({ success: false, hidden: true });
    });

    it('says it may be hidden when something breaks halfway', async () => {
        db.fail('modpack_images.select', 'throw');
        expect(await service.deleteModpack('id')).toMatchObject({ success: false, hidden: true, unconfirmed: true });
    });

    it('recognises a delete whose answer was lost', async () => {
        db.fail('modpacks.delete', 'lost');
        expect(await service.deleteModpack('id')).toEqual({ success: true });
    });

    it('refuses a stranger without writing', async () => {
        db.userId = 'other';
        expect((await service.deleteModpack('id')).success).toBe(false);
        expect(db.log).toEqual([]);
    });
});

describe('publishing a new version', () => {
    beforeEach(() => {
        pack();
        db.add('modpack_versions', { modpack_id: 'id', version: '1.0.0', file_path: 'zip', file_url: 'zip' });
    });
    const next = () => publishVersion({
        readCurrent: async () => ({ version: db.rows('modpacks')[0].version }),
        save: (state) => service.updateModpack('id', { version: state.version }),
        upload: () => R2UploadService.uploadToR2(file('zip', 'p.zip', 'application/zip'), 'id', 'modpack'),
    }, { version: '2.0.0' });
    const state = () => [db.rows('modpacks')[0].version, db.rows('modpack_versions').map(v => v.version)];

    it.each([['after', 'uploaded'], ['lost', 'uploaded']])('keeps what was committed when the answer is %s', async (mode, status) => {
        db.fail('register:modpack', mode as Mode, 1);
        expect((await next()).status).toBe(status);
        expect(state()).toEqual(['2.0.0', ['1.0.0', '2.0.0']]);
    });

    it('does not revert a partly published version', async () => {
        db.rows('modpacks')[0].upload_status = 'pending';
        db.fail('register:modpack', 'partial');
        expect((await next()).status).toBe('partial');
        expect(state()).toEqual(['2.0.0', ['1.0.0', '2.0.0']]);
    });

    it.each(['gateway', 'throw'] as Mode[])('does not revert while the request may still arrive (%s)', async (mode) => {
        db.fail('register:modpack', mode);
        expect((await next()).status).toBe('unconfirmed');
        expect(state()).toEqual(['2.0.0', ['1.0.0']]);
    });

    it('does not revert when it cannot ask', async () => {
        db.fail('register:modpack', 'refused');
        db.fail('modpack_versions.select', 'error');
        expect((await next()).status).toBe('unconfirmed');
        expect(db.rows('modpacks')[0].version).toBe('2.0.0');
    });

    it.each([['register:modpack', 'refused'], ['put:modpack', 'error']])('reverts after a certain failure at %s', async (at, mode) => {
        db.fail(at, mode as Mode);
        expect((await next()).status).toBe('reverted');
        expect(state()).toEqual(['1.0.0', ['1.0.0']]);
    });

    it('says so when reverting fails', async () => {
        db.fail('put:modpack', 'error');
        db.fail('modpacks.update', 'error', Infinity, patch => patch.version === '1.0.0');
        expect((await next()).status).toBe('revert-failed');
    });
});

// ---------------------------------------------------------------- editing screen

describe('editing', () => {
    async function openTab(tab: string, category = 'community') {
        db.reset(category === 'official' ? 'admin' : 'user');
        pack({ category });
        oldFeature();
        db.add('modpack_images', { modpack_id: 'id', image_url: 'shot-url' });
        const view = render(<EditModpackForm modpackId="id" onNavigate={vi.fn()} />);
        fireEvent.click(await screen.findByText(`editModpack.tabs.${tab}`));
        await settle();
        return view;
    }

    it('does not announce saved features that were not saved', async () => {
        await openTab('features');
        db.fail('modpack_features.insert', 'error');
        const save = screen.getAllByRole('button').find(b => /saveFeatures|features\.save|buttons\.save/i.test(b.textContent ?? ''))!;
        // An unchanged list is already saved: change it first
        db.rows('modpack_features')[0].title_i18n = { en: 'server', es: 'server' };
        await act(async () => { fireEvent.click(save); });
        await settle();
        expect(toastMock.success).not.toHaveBeenCalled();
        expect(toastMock.error).toHaveBeenCalled();
        expect(featureNames()).toEqual(['server']);
    });

    it('does not announce a deleted screenshot that is still there', async () => {
        const view = await openTab('media');
        db.fail('modpack_images.delete', 'zero');
        await act(async () => { fireEvent.click(view.container.querySelector('img[src="shot-url"]')!.parentElement!.querySelector('button')!); });
        await settle();
        expect(toastMock.success).not.toHaveBeenCalled();
        expect(toastMock.error).toHaveBeenCalled();
        expect(db.rows('modpack_images')).toHaveLength(1);
    });

    const protection = () => screen.getByText('profileOptions.stability.protectedDesc').closest('button')!;

    it.each(['official', 'partner'])('shows %s protection as it is on the server when saving fails', async (category) => {
        await openTab('settings', category);
        db.fail('modpacks.update', 'zero');
        await act(async () => { fireEvent.click(protection()); });
        await settle();
        expect(toastMock.error).toHaveBeenCalled();
        expect(protection().className).not.toContain('border-blue-500');
        expect(db.rows('modpacks')[0].allow_custom_mods).toBe(true);
    });

    it('keeps protection on once it is stored', async () => {
        await openTab('settings', 'official');
        await act(async () => { fireEvent.click(protection()); });
        await settle();
        expect(protection().className).toContain('border-blue-500');
        expect(db.rows('modpacks')[0].allow_custom_mods).toBe(false);
    });
});
