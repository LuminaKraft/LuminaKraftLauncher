// A publication that stopped halfway is resumed on its own record instead of creating a second
// one. What is stored here is only a hint (ids, public URLs and file hashes): the server is
// asked before anything of it is believed.
import { supabase } from '../services/supabaseClient';

export interface PublishDraft {
  id: string;
  userId: string;
  slug: string;
  /** What each file was stored as, keyed by its kind and content */
  uploads: Record<string, string>;
}

export interface DraftRecord {
  author_id: string;
  slug: string;
  category: string;
  is_active: boolean;
  published_at: string | null;
  upload_status: string | null;
  logo_url: string | null;
  banner_url: string | null;
}

export type DraftResolution =
  | { kind: 'new'; draft: PublishDraft }
  | { kind: 'resume'; draft: PublishDraft; record: DraftRecord }
  /** The record exists but is no longer an untouched draft of this publication */
  | { kind: 'changed' }
  /** It could not be checked: creating or reusing would be a guess */
  | { kind: 'unverified' };

const key = (userId: string, slug: string) => `publishModpackDraft:${userId}:${slug}`;

export function saveDraft(draft: PublishDraft) {
  localStorage.setItem(key(draft.userId, draft.slug), JSON.stringify(draft));
}

export function clearDraft(draft: PublishDraft) {
  localStorage.removeItem(key(draft.userId, draft.slug));
}

export function storedDraft(userId: string, slug: string): PublishDraft | null {
  try {
    const draft = JSON.parse(localStorage.getItem(key(userId, slug)) ?? 'null');
    return draft && typeof draft.id === 'string' && draft.userId === userId && draft.slug === slug
      && typeof draft.uploads === 'object' ? draft : null;
  } catch {
    return null;
  }
}

export async function resolveDraft(userId: string, slug: string, category: string): Promise<DraftResolution> {
  // The id is chosen here and stored before creating, so a lost answer can be looked up
  const fresh = (): DraftResolution => {
    const draft = { id: crypto.randomUUID(), userId, slug, uploads: {} };
    saveDraft(draft);
    return { kind: 'new', draft };
  };
  const draft = storedDraft(userId, slug);
  if (!draft) return fresh();

  const { data, error } = await (supabase as any).from('modpacks')
    .select('author_id, slug, category, is_active, published_at, upload_status, logo_url, banner_url')
    .eq('id', draft.id)
    .maybeSingle();
  if (error) return { kind: 'unverified' };
  // Deleted meanwhile (or never created)
  if (!data) return fresh();
  const record = data as DraftRecord;
  const untouched = record.author_id === userId && record.slug === slug && record.category === category
    && !record.is_active && !record.published_at;
  return untouched ? { kind: 'resume', draft, record } : { kind: 'changed' };
}

/** SHA-256 of a file, or null when it cannot be read (then nothing is skipped for it) */
export async function fileHash(file: Blob): Promise<string | null> {
  try {
    const digest = await crypto.subtle.digest('SHA-256', new Uint8Array(await file.arrayBuffer()));
    return Array.from(new Uint8Array(digest)).map(byte => byte.toString(16).padStart(2, '0')).join('');
  } catch {
    return null;
  }
}

/** One key for a set of inputs; null if any of them cannot be hashed */
export async function inputsKey(kind: string, files: Array<[string, Blob]>): Promise<string | null> {
  const parts: string[] = [];
  for (const [name, file] of files) {
    const hash = await fileHash(file);
    if (!hash) return null;
    parts.push(`${name}=${hash}`);
  }
  return `${kind}:${parts.sort().join(',')}`;
}
