import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

/** One ZIP of saves/ (`list_world_backups`) */
export interface WorldBackup {
  /** "2026-11-30_18-05-12.zip"; the name is the creation time */
  name: string;
  bytes: number;
}

export function listWorldBackups(modpackId: string): Promise<WorldBackup[]> {
  return invoke<WorldBackup[]>('list_world_backups', { modpackId });
}

export function restoreWorldBackup(modpackId: string, name: string): Promise<void> {
  return invoke('restore_world_backup', { modpackId, name });
}

/** "2026-11-30_18-05-12.zip" → Date (local time), or null for other names */
export function backupDate(name: string): Date | null {
  const m = name.match(/^(\d{4})-(\d{2})-(\d{2})_(\d{2})-(\d{2})-(\d{2})(?:-\d+)?\.zip$/);
  if (!m) return null;
  const [, y, mo, d, h, mi, s] = m.map(Number);
  return new Date(y, mo - 1, d, h, mi, s);
}

/** i18n key for an error from the backup commands or the `world-backup-failed` event */
export function worldBackupErrorKey(error: unknown): string {
  const text = String(error instanceof Error ? error.message : error);
  if (text.includes('WORLD_BACKUP_NO_SPACE')) return 'worldBackups.errors.noSpace';
  if (text.includes('WORLD_BACKUP_BUSY')) return 'worldBackups.errors.busy';
  if (text.includes('WORLD_BACKUP_NOT_FOUND')) return 'worldBackups.errors.notFound';
  return 'worldBackups.errors.generic';
}

/** The backup before an update/reinstall failed (the install went on). */
export function listenWorldBackupFailed(
  onFailed: (_modpackId: string, _errorKey: string) => void,
): Promise<() => void> {
  return listen<{ modpackId?: string; error?: string }>('world-backup-failed', (event) => {
    onFailed(event.payload?.modpackId ?? '', worldBackupErrorKey(event.payload?.error));
  });
}
