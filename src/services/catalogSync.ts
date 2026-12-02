import { supabase } from './supabaseClient';
import { announceCatalogChange } from './catalogEvents';

/** Public Broadcast topic the backend's triggers write to. The message carries no catalog data. */
export const CATALOG_TOPIC = 'catalog';
export const CATALOG_PROBE_MS = 60_000;

/**
 * One cheap query that tells whether any modpack was added, removed or edited.
 * Null when it could not run (offline): nothing can be concluded from that.
 */
async function catalogSignature(): Promise<string | null> {
  try {
    const { data, error } = await supabase
      .from('modpacks')
      .select('id, updated_at')
      .order('id');
    if (error || !data) return null;
    return (data as { id: string; updated_at: string | null }[])
      .map(row => `${row.id}:${row.updated_at}`)
      .join('|');
  } catch {
    return null;
  }
}

/**
 * Watches the server for catalog changes made elsewhere. Realtime gives them at
 * once; the probe covers a backend without the broadcast triggers and a socket
 * that is blocked or dropped. `canRun` pauses the probe (game running, window hidden).
 * Returns the function that stops watching.
 */
export function watchCatalog(canRun: () => boolean): () => void {
  let stopped = false;
  let signature: string | null = null;
  let wasSubscribed = false;

  const probe = async () => {
    if (!canRun()) return;
    const next = await catalogSignature();
    if (stopped || next === null) return;
    const changed = signature !== null && signature !== next;
    signature = next;
    if (changed) announceCatalogChange();
  };

  const channel = supabase
    .channel(CATALOG_TOPIC)
    .on('broadcast', { event: 'changed' }, () => announceCatalogChange())
    .subscribe(status => {
      if (status !== 'SUBSCRIBED') return;
      // Broadcasts sent while the socket was down are lost: reload after a reconnect
      if (wasSubscribed) announceCatalogChange();
      wasSubscribed = true;
    });

  void probe();
  const timer = setInterval(() => void probe(), CATALOG_PROBE_MS);

  return () => {
    stopped = true;
    clearInterval(timer);
    void supabase.removeChannel(channel);
  };
}
