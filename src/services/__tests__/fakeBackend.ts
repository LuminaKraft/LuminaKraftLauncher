// In-memory stand-in for Supabase and the upload functions, with fault injection.
// It follows the local Backend copy; whether production matches is not verified.
type Row = Record<string, any>;

/**
 * error: nothing applied, error answer. zero: no row matched (row security). throw: no
 * answer, nothing applied. lost: applied, no answer. For the edge functions also refused
 * (403), gateway (504, nothing applied), after (applied, 500) and partial (the version row
 * is written but publication does not finish).
 */
export type Mode = 'error' | 'zero' | 'throw' | 'lost' | 'refused' | 'gateway' | 'after' | 'partial';
interface Fault { at: string; mode: Mode; times: number; when?: (_payload: any) => boolean }

export const ORIGIN = 'http://127.0.0.1:9';

export const db = {
    tables: {} as Record<string, Row[]>,
    faults: [] as Fault[],
    log: [] as string[],
    deletedFiles: [] as string[],
    userId: 'u',
    seq: 0,
    reset(role = 'user') {
        this.tables = {
            users: [
                { id: 'u', role, partner_id: role === 'partner' ? 'p1' : null, discord_id: 'd', is_active: true },
                { id: 'other', role: 'user', partner_id: null, discord_id: 'e', is_active: true },
            ],
            partners: [{ id: 'p1', name: 'Team' }],
            modpacks: [], modpack_versions: [], modpack_images: [], modpack_features: [],
        };
        this.faults = [];
        this.log = [];
        this.deletedFiles = [];
        this.userId = 'u';
    },
    fail(at: string, mode: Mode, times = Infinity, when?: Fault['when']) {
        this.faults.push({ at, mode, times, when });
    },
    take(at: string, payload?: unknown): Mode | undefined {
        const fault = this.faults.find(f => f.at === at && f.times > 0 && (!f.when || f.when(payload)));
        if (fault) fault.times--;
        return fault?.mode;
    },
    add(table: string, row: Row) {
        const stored = { id: `${table}-${++this.seq}`, ...row };
        this.tables[table].push(stored);
        return stored;
    },
    rows(table: string) {
        return this.tables[table];
    },
};

const DEFAULTS: Record<string, Row> = {
    modpacks: { is_active: false, published_at: null, upload_status: 'pending', logo_url: null, banner_url: null },
};

function conflict(table: string, row: Row): string | null {
    if (table === 'modpacks' && db.rows(table).some(r => r.slug === row.slug)) {
        return 'duplicate key value violates unique constraint "modpacks_slug_key"';
    }
    if (table === 'modpack_versions') {
        if (!row.file_path || !row.file_url) return 'null value in column "file_path"';
        if (db.rows(table).some(r => r.modpack_id === row.modpack_id && r.version === row.version)) return 'duplicate key';
    }
    return null;
}

function query(table: string) {
    let op = 'select';
    let payload: any;
    let columns = '';
    let one: 'single' | 'maybe' | null = null;
    const filters: Array<(_row: Row) => boolean> = [];

    const run = () => {
        const at = `${table}.${op}`;
        const mode = db.take(at, payload);
        if (op !== 'select') db.log.push(at);
        if (mode === 'throw') throw new TypeError('connection reset');
        if (mode === 'error') return { data: null, error: { message: `${at} failed` } };

        const all = db.tables[table];
        let hit = mode === 'zero' ? [] : all.filter(row => filters.every(f => f(row)));
        if (op === 'insert' && mode !== 'zero') {
            hit = [];
            for (const row of [payload].flat()) {
                const message = conflict(table, row);
                if (message) return { data: null, error: { message } };
                hit.push(db.add(table, { ...DEFAULTS[table], ...row }));
            }
        } else if (op === 'update') {
            hit.forEach(row => Object.assign(row, payload));
        } else if (op === 'delete') {
            db.tables[table] = all.filter(row => !hit.includes(row));
            if (table === 'modpacks') {
                for (const child of ['modpack_versions', 'modpack_images', 'modpack_features']) {
                    db.tables[child] = db.tables[child].filter(row => !hit.some(pack => pack.id === row.modpack_id));
                }
            }
        }
        if (mode === 'lost') throw new TypeError('connection reset');

        const data = hit.map(row => columns.includes('modpack_versions (') || columns.includes('modpack_versions(')
            ? { ...row, modpack_versions: db.rows('modpack_versions').filter(v => v.modpack_id === row.id) }
            : { ...row });
        if (!one) return { data, error: null };
        if (data.length) return { data: data[0], error: null };
        return { data: null, error: one === 'single' ? { message: 'no rows' } : null };
    };

    const chain: any = {
        then: (ok: any, ko: any) => new Promise(resolve => resolve(run())).then(ok, ko),
        select: (c = '*') => { columns = c; return chain; },
        eq: (column: string, value: unknown) => { filters.push(row => row[column] === value); return chain; },
        in: (column: string, values: unknown[]) => { filters.push(row => values.includes(row[column])); return chain; },
        order: () => chain,
        limit: () => chain,
        single: () => { one = 'single'; return chain; },
        maybeSingle: () => { one = 'maybe'; return chain; },
        insert: (value: unknown) => { op = 'insert'; payload = value; return chain; },
        update: (value: unknown) => { op = 'update'; payload = value; return chain; },
        delete: () => { op = 'delete'; return chain; },
    };
    return chain;
}

export const supabase = {
    from: query,
    auth: {
        onAuthStateChange: () => ({ data: { subscription: { unsubscribe: () => {} } } }),
        getUser: async () => ({ data: { user: { id: db.userId } }, error: null }),
        getSession: async () => ({ data: { session: { access_token: 'secret-session-token', user: { id: db.userId } } } }),
    },
};

const json = (status: number, body: object) => ({
    ok: status < 300, status, statusText: `status ${status}`, json: async () => body, text: async () => JSON.stringify(body),
});

function commit(body: any, partial: boolean) {
    const pack = db.rows('modpacks').find(row => row.id === body.modpackId)!;
    if (body.fileType === 'screenshot') {
        db.add('modpack_images', { modpack_id: pack.id, image_url: body.fileUrl, image_path: body.fileKey });
        return;
    }
    if (body.fileType !== 'modpack') {
        pack[`${body.fileType}_url`] = body.fileUrl;
        return;
    }
    const version = body.officialUpdate?.version ?? pack.version;
    const values = {
        file_path: body.fileKey, file_url: body.fileUrl, file_size: body.fileSize, file_sha256: body.fileSha256 ?? null,
        changelog_i18n: body.officialUpdate?.changelog ?? { en: 'Initial release' },
    };
    const row = db.rows('modpack_versions').find(v => v.modpack_id === pack.id && v.version === version);
    if (row) Object.assign(row, values);
    else db.add('modpack_versions', { modpack_id: pack.id, version, ...values });
    if (!partial) Object.assign(pack, { version, upload_status: 'completed' });
}

export async function fakeFetch(url: string, init: any): Promise<any> {
    if (!url.startsWith(ORIGIN)) throw new Error(`Blocked request outside the fixture: ${url}`);
    const body = init.method === 'PUT' ? null : JSON.parse(init.body);
    const kind = init.method === 'PUT' ? url.split('/r2/')[1].split('/')[0] : body.fileType;
    const stage = init.method === 'PUT' ? 'put'
        : url.endsWith('get-r2-presigned-url') ? 'presign'
            : url.endsWith('register-modpack-upload') ? 'register' : 'delete-files';
    const at = stage === 'delete-files' ? stage : `${stage}:${kind}`;
    const mode = db.take(at, body);
    db.log.push(at);
    if (mode === 'throw') throw new TypeError('connection reset');
    if (mode === 'refused') return json(403, { error: 'Forbidden' });
    if (mode === 'gateway') return json(504, { error: 'Gateway timeout' });
    if (mode === 'error') return json(500, { error: `${at} failed` });

    if (stage === 'presign') {
        const key = `r2/${kind}/${++db.seq}-${body.filename}`;
        return json(200, {
            url: `${ORIGIN}/${key}`, publicUrl: `${ORIGIN}/${key}`, fileKey: key, signedHeaders: {},
            officialUpdate: Boolean(body.officialUpdate),
        });
    }
    if (stage === 'register') commit(body, mode === 'partial');
    if (stage === 'delete-files') db.deletedFiles.push(...body.filePaths);
    if (mode === 'lost') throw new TypeError('connection reset');
    if (mode === 'after' || mode === 'partial') return json(500, { error: 'Failed after writing' });
    return json(200, body?.officialUpdate
        ? { success: true, releaseId: 'release', version: body.officialUpdate.version }
        : { success: true });
}
