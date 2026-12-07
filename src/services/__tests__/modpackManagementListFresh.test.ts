import { describe, it, expect, vi, beforeEach } from 'vitest';

/**
 * Fake supabase query builder. Every table has a queue of answers, one per query
 * made against it, in order; the builder is thenable so `await` resolves it and
 * `.single()` / `.order()` / `.eq()` can end a query.
 */
const answers = new Map<string, unknown[]>();
const fromMock = vi.fn();

function answer(table: string, ...results: unknown[]) {
  answers.set(table, [...(answers.get(table) ?? []), ...results]);
}

function builder(result: unknown) {
  const b: Record<string, unknown> = {};
  for (const m of ['select', 'eq', 'or', 'order', 'update', 'delete', 'insert', 'single', 'maybeSingle']) b[m] = () => b;
  b.then = (res: (_v: unknown) => unknown, rej: (_e: unknown) => unknown) => Promise.resolve(result).then(res, rej);
  return b;
}

vi.mock('../supabaseClient', () => ({
  supabase: {
    auth: {
      onAuthStateChange: vi.fn(),
      getUser: vi.fn(async () => ({ data: { user: { id: 'u1' } }, error: null })),
      getSession: vi.fn(async () => ({ data: { session: null } })),
    },
    from: (table: string) => {
      fromMock(table);
      const queue = answers.get(table) ?? [];
      return builder(queue.length ? queue.shift() : { data: null, error: null });
    },
  },
  supabaseUrl: 'http://localhost',
}));

import { ModpackManagementService } from '../modpackManagementService';

const service = ModpackManagementService.getInstance();

const OLD = [{ id: 'a', is_active: true }];
const NEW = [{ id: 'a', is_active: false }];

/** One full getUserModpacks round: the user profile, then the list */
function listAnswer(rows: unknown[]) {
  answer('users', { data: { role: 'user', partner_id: null }, error: null });
  answer('modpacks', { data: rows, error: null });
}

describe('the "my modpacks" list is not left stale after a change', () => {
  beforeEach(() => {
    answers.clear();
    fromMock.mockClear();
    service.clearCache();
  });

  it('is served from cache while nothing changes (the premise of the tests below)', async () => {
    listAnswer(OLD);
    expect(await service.getUserModpacks()).toEqual(OLD);
    expect(await service.getUserModpacks()).toEqual(OLD);
    expect(fromMock.mock.calls.filter(([t]) => t === 'modpacks')).toHaveLength(1);
  });

  it('shows the new state right after an edit', async () => {
    listAnswer(OLD);
    await service.getUserModpacks();

    // updateModpack: ownership check (modpack + user) and the update itself
    answer('modpacks', { data: { author_id: 'u1', category: 'community', partner_id: null }, error: null }, { data: [{ id: 'a' }], error: null });
    answer('users', { data: { id: 'u1', role: 'user', partner_id: null }, error: null });
    // isActive=false skips the published_at lookup
    expect(await service.updateModpack('a', { isActive: false })).toEqual({ success: true });

    listAnswer(NEW);
    expect(await service.getUserModpacks()).toEqual(NEW);
  });

  it('shows the new state right after a delete', async () => {
    listAnswer(OLD);
    await service.getUserModpacks();

    answer('modpacks',
      { data: { id: 'a', author_id: 'u1', category: 'community', partner_id: null, logo_url: null, banner_url: null, modpack_versions: [] }, error: null },
      // hidden first: ownership check and the write
      { data: { author_id: 'u1', category: 'community', partner_id: null }, error: null },
      { data: [{ id: 'a' }], error: null },
      { data: [{ id: 'a' }], error: null }, // the delete itself
    );
    answer('users', { data: { id: 'u1', role: 'user', partner_id: null }, error: null }, { data: { id: 'u1', role: 'user', partner_id: null }, error: null });
    answer('modpack_images', { data: [], error: null });
    expect(await service.deleteModpack('a')).toEqual({ success: true });

    listAnswer([]);
    expect(await service.getUserModpacks()).toEqual([]);
  });

  it('shows the new modpack right after creating one', async () => {
    listAnswer([]);
    await service.getUserModpacks();

    vi.spyOn(service, 'canManageModpacks').mockResolvedValue({ canManage: true, role: 'user', partnerName: null } as never);
    answer('users', { data: { id: 'u1', partner_id: null }, error: null });
    answer('modpacks', { data: { id: 'new' }, error: null });
    const created = await service.createModpack({
      slug: 'new', category: 'community', name: { en: 'New' }, shortDescription: {}, description: {},
      version: '1.0.0', minecraftVersion: '1.20.1', modloader: 'forge', modloaderVersion: '47.0.0',
    });
    expect(created).toEqual({ success: true, modpackId: 'new' });

    listAnswer([{ id: 'new' }]);
    expect(await service.getUserModpacks()).toEqual([{ id: 'new' }]);
  });

  it('keeps the cached list when the server refuses the edit (nothing changed)', async () => {
    listAnswer(OLD);
    await service.getUserModpacks();

    answer('modpacks', { data: { author_id: 'u1', category: 'community', partner_id: null }, error: null }, { error: { message: 'RLS denied' } });
    answer('users', { data: { id: 'u1', role: 'user', partner_id: null }, error: null });
    expect(await service.updateModpack('a', { isActive: false })).toEqual({ success: false, error: 'RLS denied' });

    expect(await service.getUserModpacks()).toEqual(OLD); // still cached, no refetch
  });

  it('does not cache an answer that was already in flight when the list was invalidated', async () => {
    let release!: (_v: unknown) => void;
    const slowList = new Promise((r) => { release = r; });
    answer('users', { data: { role: 'user', partner_id: null }, error: null });
    answer('modpacks', slowList);
    const inFlight = service.getUserModpacks(); // starts fetching the old state
    await vi.waitFor(() => expect(fromMock.mock.calls.filter(([t]) => t === 'modpacks')).toHaveLength(1));

    service.invalidateUserModpacks(); // an edit lands meanwhile
    release({ data: OLD, error: null });
    expect(await inFlight).toEqual(OLD); // its own caller still gets what it asked for

    listAnswer(NEW);
    expect(await service.getUserModpacks()).toEqual(NEW); // but the stale answer was not kept
  });
});
