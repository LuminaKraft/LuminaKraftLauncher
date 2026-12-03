import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { CATALOG_CHANGED_EVENT, isCatalogWrite } from '../catalogEvents';
import { CATALOG_PROBE_MS, watchCatalog } from '../catalogSync';

const server = vi.hoisted(() => ({
  rows: [] as { id: string; updated_at: string }[],
  broadcast: () => {},
  status: (_status: string) => {},
  removed: 0,
}));

vi.mock('../supabaseClient', () => {
  const channel = {
    on: (_type: string, _filter: unknown, handler: () => void) => {
      server.broadcast = handler;
      return channel;
    },
    subscribe: (handler: (_status: string) => void) => {
      server.status = handler;
      return channel;
    },
  };
  return {
    supabase: {
      from: () => ({ select: () => ({ order: async () => ({ data: server.rows, error: null }) }) }),
      channel: () => channel,
      removeChannel: async () => { server.removed++; },
    },
  };
});

describe('isCatalogWrite', () => {
  const base = 'https://x.supabase.co';

  it('reports writes to catalog tables and upload functions', () => {
    expect(isCatalogWrite(`${base}/rest/v1/modpacks?id=eq.1`, 'PATCH')).toBe(true);
    expect(isCatalogWrite(`${base}/rest/v1/modpack_images`, 'POST')).toBe(true);
    expect(isCatalogWrite(`${base}/functions/v1/delete-modpack-files`, 'POST')).toBe(true);
  });

  it('ignores reads, RPCs and other tables', () => {
    expect(isCatalogWrite(`${base}/rest/v1/modpacks?select=id`)).toBe(false);
    expect(isCatalogWrite(`${base}/rest/v1/rpc/modpacks_i18n`, 'POST')).toBe(false);
    expect(isCatalogWrite(`${base}/rest/v1/modpack_stats`, 'POST')).toBe(false);
  });
});

describe('watchCatalog', () => {
  const changes = vi.fn();
  let stop = () => {};

  beforeEach(() => {
    vi.useFakeTimers();
    server.rows = [{ id: 'a', updated_at: '1' }];
    server.removed = 0;
    changes.mockClear();
    window.addEventListener(CATALOG_CHANGED_EVENT, changes);
  });

  afterEach(() => {
    stop();
    window.removeEventListener(CATALOG_CHANGED_EVENT, changes);
    vi.useRealTimers();
  });

  const nextProbe = () => vi.advanceTimersByTimeAsync(CATALOG_PROBE_MS);

  it('announces edits and deletions found by the probe, and nothing otherwise', async () => {
    stop = watchCatalog(() => true);
    await nextProbe();
    expect(changes).not.toHaveBeenCalled();

    server.rows = [{ id: 'a', updated_at: '2' }];
    await nextProbe();
    expect(changes).toHaveBeenCalledTimes(1);

    server.rows = [];
    await nextProbe();
    expect(changes).toHaveBeenCalledTimes(2);
  });

  it('does not probe while paused', async () => {
    let allowed = true;
    stop = watchCatalog(() => allowed);
    await nextProbe();
    allowed = false;
    server.rows = [];
    await nextProbe();
    expect(changes).not.toHaveBeenCalled();
  });

  it('announces broadcasts and reconnections, then lets go of the channel', () => {
    stop = watchCatalog(() => false);
    server.status('SUBSCRIBED');
    expect(changes).not.toHaveBeenCalled();
    server.broadcast();
    server.status('CHANNEL_ERROR');
    server.status('SUBSCRIBED');
    expect(changes).toHaveBeenCalledTimes(2);
    stop();
    expect(server.removed).toBe(1);
  });
});
