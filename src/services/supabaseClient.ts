import { createClient } from '@supabase/supabase-js';
import type { Database, Tables, Updates } from '../types/supabase';
import { announceCatalogChange, isCatalogWrite } from './catalogEvents';
import { SESSION_STORAGE_KEY, sessionStorageAdapter } from './sessionGuard';

// Export types for use in other services
export type { Tables, Updates };

// Supabase configuration from environment variables
const supabaseUrl = import.meta.env.VITE_SUPABASE_URL || 'https://dummy.supabase.co';
const supabaseAnonKey = import.meta.env.VITE_SUPABASE_ANON_KEY || 'dummy';

export const isSupabaseConfigured = Boolean(
  import.meta.env.VITE_SUPABASE_URL && import.meta.env.VITE_SUPABASE_ANON_KEY
);

/**
 * Export Supabase URL for use in services
 */
export { supabaseUrl };

/**
 * Supabase client singleton
 * This client is configured with the anon key and will use Row Level Security (RLS)
 * to enforce permissions based on the authenticated user or anonymous session.
 */
/** Database/auth requests give up after this long instead of leaving the launcher loading forever */
export const SUPABASE_REQUEST_TIMEOUT_MS = 30_000;

/**
 * fetch with a timeout for database and auth calls. Edge functions (`/functions/v1/`)
 * are left alone: uploads and other server work can legitimately take longer.
 */
export function fetchWithTimeout(...[input, init]: Parameters<typeof fetch>): Promise<Response> {
  const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
  if (url.includes('/functions/v1/') || init?.signal || typeof AbortSignal.timeout !== 'function') {
    return fetch(input, init);
  }
  return fetch(input, { ...init, signal: AbortSignal.timeout(SUPABASE_REQUEST_TIMEOUT_MS) });
}

/** fetchWithTimeout that also reports successful catalog writes, wherever they are made from */
async function fetchAndAnnounce(...args: Parameters<typeof fetch>): Promise<Response> {
  const [input, init] = args;
  let response = await fetchWithTimeout(input, init);
  const url = typeof input === 'string' ? input : input instanceof URL ? input.href : input.url;
  const method = init?.method ?? (typeof input === 'object' && 'method' in input ? input.method : 'GET');
  // auth-js deletes the session when a refresh fails with anything it does not know is
  // temporary, rate limits and plain 500s included
  if (url.includes('/auth/v1/token') && url.includes('grant_type=refresh_token')
    && (response.status === 429 || response.status >= 500)) {
    response = new Response(response.body, { status: 503, headers: response.headers });
  }
  if (response.ok && isCatalogWrite(url, method)) announceCatalogChange();
  return response;
}

export const supabase = createClient<Database>(supabaseUrl, supabaseAnonKey, {
  auth: {
    // Auto-refresh tokens
    autoRefreshToken: true,
    // Persist session in localStorage
    persistSession: true,
    // Detect session from URL (useful for OAuth callbacks)
    detectSessionInUrl: true,
    // Storage key
    storageKey: SESSION_STORAGE_KEY,
    storage: sessionStorageAdapter,
  },
  global: {
    headers: {
      'x-luminakraft-client': 'luminakraft-launcher',
    },
    fetch: fetchAndAnnounce,
  },
});

/**
 * Helper function to check if the user is authenticated
 */
export async function isAuthenticated(): Promise<boolean> {
  const {
    data: { session },
  } = await supabase.auth.getSession();
  return session !== null && !session.user.is_anonymous;
}

/**
 * Helper function to check if the user has a specific role
 */
export async function hasRole(role: 'admin' | 'partner' | 'user'): Promise<boolean> {
  const {
    data: { user },
  } = await supabase.auth.getUser();

  if (!user) return false;

  const { data: profile } = await supabase
    .from('users')
    .select('role')
    .eq('id', user.id)
    .single<Pick<Tables<'users'>, 'role'>>();

  return profile?.role === role;
}

/**
 * Helper function to get user profile
 */
export async function getUserProfile() {
  const {
    data: { user },
  } = await supabase.auth.getUser();

  if (!user) return null;

  const { data: profile, error } = await supabase
    .from('users')
    .select('*')
    .eq('id', user.id)
    .single();

  if (error) {
    console.error('Error fetching user profile:', error);
    return null;
  }

  return profile;
}

/**
 * Type-safe helper to update user data
 * This ensures the update data matches the Users table schema
 */
export async function updateUser(userId: string, updates: Partial<Tables<'users'>>) {
  return await supabase
    .from('users')
    .update(updates as never)
    .eq('id', userId);
}
