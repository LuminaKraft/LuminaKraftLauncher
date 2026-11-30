/**
 * Name and id of a modpack imported from a local ZIP / .mrpack.
 *
 * The context (UI state, Cancel button) and the service (backend install, progress
 * events, instance folder) must derive the same id, or Cancel targets an install
 * that does not exist. The id keeps its case so existing instance folders still match.
 */

/** Display name: the manifest name, or the file name without its extension */
export function importedModpackName(manifestName: unknown, filePath: string): string {
  if (typeof manifestName === 'string' && manifestName.trim() !== '') {
    return manifestName;
  }
  const fileName = filePath.split(/[\\/]/).pop() || 'modpack';
  return fileName.replace(/\.(zip|mrpack)$/i, '') || 'modpack';
}

/** Id safe for event names and folder names: letters, digits, `-` and `_` only */
export function importedModpackId(manifestName: unknown, filePath: string): string {
  return importedModpackName(manifestName, filePath)
    .replace(/[^a-zA-Z0-9\-_]/g, '_')
    .replace(/_{2,}/g, '_');
}
