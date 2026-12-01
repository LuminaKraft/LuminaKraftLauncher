/**
 * Which folders a modpack creator can protect (custom protected paths).
 * Keep in sync with `sanitize_protected_paths` in src-tauri/src/modpack/integrity.rs:
 * the launcher ignores the "blocked" ones, so protecting them does nothing.
 */

const RUNTIME_WRITTEN_DIRS = [
  'config', 'saves', 'logs', 'crash-reports', 'screenshots', 'backups', 'debug',
  'downloads', 'local', 'journeymap', 'xaeroworldmap', 'xaerowaypoints', 'xaerominimap',
  'schematics', 'shaderpacks', '.fabric', '.mixin.out', '.cache',
  'mods', 'resourcepacks',
];

const RUNTIME_WRITTEN_FILES = [
  'options.txt', 'optionsof.txt', 'optionsshaders.txt', 'servers.dat', 'servers.dat_old',
  'usercache.json', 'usernamecache.json', 'realms_persistence.json',
];

/**
 * - `blocked`: unsafe, or a folder/file the game changes while playing (always ignored)
 * - `risky`: a file inside `config/` (allowed, but many mods rewrite their config on start)
 * - `ok`: a static folder such as `kubejs/` or `defaultconfigs/`
 */
export type ProtectedPathStatus = 'ok' | 'risky' | 'blocked';

export function normalizeProtectedPath(path: string): string {
  return path.trim().replace(/\\/g, '/').replace(/^(\.\/)+/, '').replace(/\/+$/, '');
}

export function classifyProtectedPath(path: string): ProtectedPathStatus {
  const cleaned = normalizeProtectedPath(path);
  if (
    !cleaned ||
    cleaned === '.' ||
    cleaned.startsWith('/') ||
    cleaned.split('/').some(part => part === '..' || part === '') ||
    /^[a-zA-Z]:/.test(cleaned)
  ) {
    return 'blocked';
  }
  const lower = cleaned.toLowerCase();
  const first = lower.split('/')[0];
  const fileName = lower.split('/').pop() ?? '';
  if (
    RUNTIME_WRITTEN_DIRS.includes(lower) ||
    (first !== 'config' && RUNTIME_WRITTEN_DIRS.includes(first)) ||
    RUNTIME_WRITTEN_FILES.includes(fileName)
  ) {
    return 'blocked';
  }
  return first === 'config' ? 'risky' : 'ok';
}
