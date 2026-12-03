/**
 * "The catalog may have changed" signal. It comes from writes made by this
 * launcher, from the backend's Realtime broadcast and from the periodic probe.
 * LauncherContext answers it by reloading and then emitting `catalog-updated`.
 * Kept free of imports so the Supabase client can use it without a cycle.
 */
export const CATALOG_CHANGED_EVENT = 'luminakraft:catalog-changed';
export const CATALOG_UPDATED_EVENT = 'luminakraft:catalog-updated';

export function announceCatalogChange(): void {
  if (typeof window === 'undefined') return;
  window.dispatchEvent(new CustomEvent(CATALOG_CHANGED_EVENT));
}

const CATALOG_TABLE = /\/rest\/v1\/(modpacks|modpack_versions|modpack_images|modpack_features|modpack_collaborators|partners)(\?|$)/;
const CATALOG_FUNCTION = /\/functions\/v1\/(register-modpack-upload|upload-modpack-file|delete-modpack-files)(\?|$)/;

/** True for a request that changes what the catalog shows (reads and RPCs are not) */
export function isCatalogWrite(url: string, method = 'GET'): boolean {
  const verb = method.toUpperCase();
  if (verb === 'GET' || verb === 'HEAD' || verb === 'OPTIONS') return false;
  return CATALOG_TABLE.test(url) || CATALOG_FUNCTION.test(url);
}
