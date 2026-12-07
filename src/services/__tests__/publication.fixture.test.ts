import { File } from 'node:buffer';
import { webcrypto } from 'node:crypto';
import { createServer } from 'node:http';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import upload from '../r2UploadService';
import { ModpackManagementService } from '../modpackManagementService';

const fake = vi.hoisted(() => ({ rpc: vi.fn(), from: vi.fn(), getUser: vi.fn(), getSession: vi.fn(), onAuthStateChange: vi.fn() }));
vi.mock('../supabaseClient', () => ({ supabase: { from: fake.from, rpc: fake.rpc, auth: fake } }));

beforeEach(() => {
    vi.resetAllMocks();
    ModpackManagementService.getInstance().clearCache();
    fake.getSession.mockResolvedValue({ data: { session: { access_token: 'fixture-session' } } });
    fake.getUser.mockResolvedValue({ data: { user: { id: 'fixture-user' } } });
    vi.stubGlobal('crypto', webcrypto);
});
afterEach(() => vi.unstubAllGlobals());

const origin = 'http://127.0.0.1:9';
const presign = origin + '/functions/v1/get-r2-presigned-url';
const register = origin + '/functions/v1/register-modpack-upload';
const put = origin + '/fixture/signed';
const publicUrl = origin + '/fixture/public';

function installTransport(signedUrl = put, putStatus = 200) {
    const calls: string[] = [];
    vi.stubGlobal('fetch', async (input: string, init: NonNullable<Parameters<typeof fetch>[1]>) => {
        calls.push(`${init.method} ${input}`);
        if (input === presign) {
            expect(init.method).toBe('POST');
            expect(JSON.parse(String(init.body))).toEqual({
                filename: 'fixture.zip', fileType: 'modpack', modpackId: 'fixture-pack',
            });
            return Response.json({ url: signedUrl, signedHeaders: { 'x-fixture': 'local' }, publicUrl, fileKey: 'fixture' });
        }
        if (input === put) {
            expect(init.method).toBe('PUT');
            expect(new Headers(init.headers).get('x-fixture')).toBe('local');
            expect(new Uint8Array(init.body as ArrayBuffer)).toEqual(new Uint8Array([1, 2, 3]));
            return new Response(null, { status: putStatus, statusText: putStatus === 200 ? 'OK' : 'Fixture failure' });
        }
        if (input === register) {
            expect(init.method).toBe('POST');
            expect(JSON.parse(String(init.body))).toEqual({
                modpackId: 'fixture-pack', fileType: 'modpack', fileUrl: publicUrl, fileKey: 'fixture',
                fileSize: 3, fileSha256: '039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81',
            });
            return Response.json({ ok: true });
        }
        throw new Error('Blocked HTTP destination outside fixture');
    });
    return calls;
}

function sendPack() {
    const file = new File([new Uint8Array([1, 2, 3])], 'fixture.zip');
    return upload.uploadToR2(file as unknown as globalThis.File, 'fixture-pack');
}

it('presigns, uploads the exact signed file and registers verified bytes in order', async () => {
    const calls = installTransport();
    await expect(sendPack()).resolves.toMatchObject({ fileUrl: publicUrl, fileSize: 3 });
    expect(calls).toEqual([`POST ${presign}`, `PUT ${put}`, `POST ${register}`]);
});

it('never registers an upload rejected by the simulated bucket', async () => {
    const calls = installTransport(put, 500);
    await expect(sendPack()).rejects.toThrow('R2 upload failed');
    expect(calls).toEqual([`POST ${presign}`, `PUT ${put}`]);
});

it('does not send an out-of-fixture signed URL or register it', async () => {
    const listener = vi.fn();
    const server = createServer(listener);
    await new Promise<void>(resolve => server.listen(0, '127.0.0.1', resolve));
    try {
        const address = server.address();
        if (!address || typeof address === 'string') throw new Error('Fixture listener unavailable');
        const decoy = `http://127.0.0.1:${address.port}/decoy`;
        const calls = installTransport(decoy);
        await expect(sendPack()).rejects.toThrow('Blocked HTTP destination');
        expect(calls).toEqual([`POST ${presign}`, `PUT ${decoy}`]);
        expect(listener).not.toHaveBeenCalled();
    } finally {
        await new Promise<void>(resolve => server.close(() => resolve()));
    }
});

function readRow(row: object) {
    return { select: vi.fn().mockReturnThis(), eq: vi.fn().mockReturnThis(), single: vi.fn().mockResolvedValue({ data: row }) };
}

it.each([['admin', true], ['partner', true], ['user', false]] as const)(
    'grants the expected catalog access to %s',
    async (role, canManage) => {
        const profile = readRow({ role, discord_id: 'fixture-discord', partner_id: role === 'partner' ? 'partner-id' : null });
        const partner = readRow({ name: 'Fixture Team' });
        fake.from.mockImplementation(table => table === 'users' ? profile : partner);
        const service = ModpackManagementService.getInstance();
        await expect(service.canManageModpacks()).resolves.toMatchObject({ role, canManage });
        expect(profile.eq).toHaveBeenCalledWith('id', 'fixture-user');
        expect(partner.single).toHaveBeenCalledTimes(role === 'partner' ? 1 : 0);
    },
);

it('denies removing another author’s pack without issuing a mutation', async () => {
    const pack = { ...readRow({ id: 'victim', author_id: 'other-user', category: 'community' }), delete: vi.fn() };
    const user = readRow({ id: 'fixture-user', role: 'user' });
    fake.from.mockImplementation(table => table === 'modpacks' ? pack : user);
    const service = ModpackManagementService.getInstance();
    await expect(service.deleteModpack('victim')).resolves.toMatchObject({ success: false });
    expect(pack.eq).toHaveBeenCalledWith('id', 'victim');
    expect(pack.delete).not.toHaveBeenCalled();
});

it('allows an owner to update only the selected personal pack with its translated names', async () => {
    const written = vi.fn().mockResolvedValue({ data: [{ id: 'personal-fixture' }], error: null });
    const mutation = { eq: vi.fn().mockReturnValue({ select: written }) };
    const pack = {
        ...readRow({ author_id: 'fixture-user', category: 'community', partner_id: null }),
        update: vi.fn().mockReturnValue(mutation),
    };
    const user = readRow({ id: 'fixture-user', role: 'user', partner_id: null });
    fake.from.mockImplementation(table => table === 'modpacks' ? pack : user);
    const service = ModpackManagementService.getInstance();
    const name = { en: 'My Fixture', es: 'Mi ejemplo' };
    await expect(service.updateModpack('personal-fixture', { name })).resolves.toEqual({ success: true });
    expect(pack.update).toHaveBeenCalledExactlyOnceWith({ name_i18n: name });
    expect(mutation.eq).toHaveBeenCalledExactlyOnceWith('id', 'personal-fixture');
});

const officialUpdate = {
    expectedVersion: '1.2.0',
    version: '1.3.0',
    changelog: { en: 'New mods', es: 'Mods nuevos' },
    recommendedRam: 4096,
};
const digest = '039058c6f2c0cb492c533b0a4d14ef77cc0f78abccced5287d84a1a2011cfb81';

function sendOfficialPack() {
    const file = new File([new Uint8Array([1, 2, 3])], 'fixture.zip');
    return upload.uploadToR2(file as unknown as globalThis.File, 'fixture-pack', 'modpack', undefined, undefined, officialUpdate);
}

function installOfficialTransport({
    supportsConfirmation = true,
    putStatus = 200,
    confirm = async () => Response.json({ success: true, releaseId: 'published', version: officialUpdate.version }),
} = {}) {
    const calls: string[] = [];
    vi.stubGlobal('fetch', async (input: string, init: NonNullable<Parameters<typeof fetch>[1]>) => {
        calls.push(input);
        if (input === presign) {
            expect(JSON.parse(String(init.body))).toMatchObject({ officialUpdate, fileSize: 3, fileSha256: digest });
            return Response.json({
                url: put, signedHeaders: { 'If-None-Match': '*', 'content-type': 'application/octet-stream' },
                publicUrl, fileKey: 'fixture', officialUpdate: supportsConfirmation,
            });
        }
        if (input === put) {
            expect(new Headers(init.headers).get('if-none-match')).toBe('*');
            expect(new Uint8Array(init.body as ArrayBuffer)).toEqual(new Uint8Array([1, 2, 3]));
            return new Response(null, { status: putStatus });
        }
        if (input === register) {
            expect(JSON.parse(String(init.body))).toMatchObject({
                officialUpdate, fileKey: 'fixture', fileUrl: publicUrl, fileSize: 3, fileSha256: digest,
            });
            return confirm();
        }
        throw new Error('Blocked HTTP destination outside fixture');
    });
    return calls;
}

it('commits an official ZIP and its changelog without writing the catalog from the launcher', async () => {
    const calls = installOfficialTransport();
    await expect(sendOfficialPack()).resolves.toMatchObject({ fileUrl: publicUrl, fileSha256: digest });
    expect(calls).toEqual([presign, put, register]);
    expect(fake.from).not.toHaveBeenCalled();
});

it('stops an official upload when the deployed Backend does not support confirmation', async () => {
    const calls = installOfficialTransport({ supportsConfirmation: false });
    await expect(sendOfficialPack()).rejects.toThrow('does not support official release confirmation');
    expect(calls).toEqual([presign]);
});

it('does not confirm an official release when the signed PUT fails', async () => {
    const calls = installOfficialTransport({ putStatus: 412 });
    await expect(sendOfficialPack()).rejects.toThrow('R2 upload failed');
    expect(calls).toEqual([presign, put]);
    expect(fake.from).not.toHaveBeenCalled();
});

it('does not retry a revoked administrator or treat an unconfirmed release as success', async () => {
    const calls = installOfficialTransport({ confirm: async () => Response.json({ error: 'Forbidden' }, { status: 403 }) });
    await expect(sendOfficialPack()).rejects.toThrow('Forbidden');
    expect(calls).toEqual([presign, put, register]);
});

it('reconciles a lost response only with the exact published artifact and both changelogs', async () => {
    const row = {
        file_url: publicUrl, file_path: 'fixture', file_sha256: digest, file_size: 3,
        changelog_i18n: officialUpdate.changelog,
    };
    fake.from.mockReturnValue({
        select: vi.fn().mockReturnThis(),
        eq: vi.fn().mockReturnThis(),
        maybeSingle: vi.fn().mockResolvedValue({ data: row, error: null }),
    });
    const calls = installOfficialTransport({ confirm: async () => { throw new Error('Connection lost'); } });
    await expect(sendOfficialPack()).resolves.toMatchObject({ fileSha256: digest });
    expect(calls).toEqual([presign, put, register]);
    expect(fake.from).toHaveBeenCalledWith('modpack_versions');
});

it('retires a version with one catalog RPC and leaves package storage untouched', async () => {
    fake.rpc.mockResolvedValue({ data: '1.2.0', error: null });
    const storage = vi.fn();
    vi.stubGlobal('fetch', storage);
    const service = ModpackManagementService.getInstance();

    await expect(service.deleteModpackVersion('version-id', 'pack-id')).resolves.toEqual({
        success: true, currentVersion: '1.2.0',
    });
    expect(fake.rpc).toHaveBeenCalledExactlyOnceWith('retire_modpack_version', {
        p_modpack: 'pack-id', p_version: 'version-id',
    });
    expect(fake.from).not.toHaveBeenCalled();
    expect(storage).not.toHaveBeenCalled();
});

it('does not start storage cleanup when retirement is rejected', async () => {
    fake.rpc.mockResolvedValue({ data: null, error: { message: 'Retirement refused' } });
    const storage = vi.fn();
    vi.stubGlobal('fetch', storage);

    await expect(ModpackManagementService.getInstance().deleteModpackVersion('version-id', 'pack-id'))
        .resolves.toEqual({ success: false, error: 'Retirement refused' });
    expect(storage).not.toHaveBeenCalled();
});
