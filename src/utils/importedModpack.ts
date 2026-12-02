/**
 * Name and id of a modpack imported from a local ZIP / .mrpack.
 *
 * The context (UI state, Cancel button) and the service (backend install, progress
 * events, instance folder) must derive the same id, or Cancel targets an install
 * that does not exist. The id keeps its case so existing instance folders still match.
 */

import { invoke } from '@tauri-apps/api/core';

/** Display name: the manifest name, or the file name without its extension */
export function importedModpackName(manifestName: unknown, filePath: string): string {
  if (typeof manifestName === 'string' && manifestName.trim() !== '') {
    return manifestName;
  }
  const fileName = filePath.split(/[\\/]/).pop() || 'modpack';
  return fileName.replace(/\.(zip|mrpack)$/i, '') || 'modpack';
}

/**
 * Modloader a manifest asks for, or null when it names none (or no version of it).
 * Never guess one: a made-up version only fails later, as a download error.
 */
export function importedModloader(manifest: any, isModrinth: boolean): { loader: string; version: string } | null {
  if (isModrinth) {
    const dependencies = manifest.dependencies || {};
    const known = [['forge', 'forge'], ['neoforge', 'neoforge'], ['fabric-loader', 'fabric'], ['quilt-loader', 'quilt']];
    const found = known.find(([key]) => dependencies[key]);
    return found ? { loader: found[1], version: dependencies[found[0]] } : null;
  }

  const loaders: Array<{ id?: string; primary?: boolean }> = manifest.minecraft?.modLoaders || [];
  // CurseForge ids look like "forge-47.4.2"
  const [loader, ...rest] = ((loaders.find((entry) => entry.primary) ?? loaders[0])?.id || '').split('-');
  const version = rest.join('-');
  return loader && version ? { loader, version } : null;
}

/**
 * Actions that only need the instance on disk, not the catalog entry. A modpack
 * imported from a file is never in the catalog, so only these work for it.
 * Repair reads Minecraft/loader versions from the instance metadata; Reinstall asks
 * the player for the modpack file again.
 */
export function canRunWithoutCatalog(action: string): boolean {
  return action === 'launch' || action === 'stop' || action === 'repair' || action === 'reinstall';
}

/** Id safe for event names and folder names: letters, digits, `-` and `_` only */
export function importedModpackId(manifestName: unknown, filePath: string): string {
  return importedModpackName(manifestName, filePath)
    .replace(/[^a-zA-Z0-9\-_]/g, '_')
    .replace(/_{2,}/g, '_');
}

/**
 * Manifest of a modpack file. The backend reads just that entry from the ZIP: reading the
 * whole file here (it can be hundreds of MB) used to fill the web view's memory.
 */
export async function readModpackManifest(filePath: string): Promise<{ manifest: any; isModrinth: boolean; overrideFiles: string[] }> {
  const result = await invoke<{ manifest: string; isModrinth: boolean; overrideFiles: string[] }>('read_modpack_manifest', { filePath });
  return { manifest: JSON.parse(result.manifest), isModrinth: result.isModrinth, overrideFiles: result.overrideFiles };
}
