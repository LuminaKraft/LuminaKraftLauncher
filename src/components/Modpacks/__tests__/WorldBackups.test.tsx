import { describe, it, expect, vi, beforeEach } from 'vitest';
import { render, screen, fireEvent, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';
import { WorldBackups } from '../WorldBackups';
import { backupDate, worldBackupErrorKey } from '../../../utils/worldBackups';
import en from '../../../locales/en/common.json';
import es from '../../../locales/es/common.json';

vi.mock('react-i18next', () => ({
  useTranslation: () => ({ t: (key: string) => key, i18n: { language: 'en' } }),
}));
vi.mock('react-hot-toast', () => ({ default: { success: vi.fn(), error: vi.fn() } }));

const invokeMock = vi.mocked(invoke);

describe('WorldBackups', () => {
  beforeEach(() => {
    invokeMock.mockReset();
    vi.mocked(toast.success).mockReset();
    vi.mocked(toast.error).mockReset();
  });

  it('says so when there are no backups', async () => {
    invokeMock.mockResolvedValueOnce([]);
    render(<WorldBackups modpackId="pack" />);
    await waitFor(() => expect(screen.getByText('worldBackups.none')).toBeInTheDocument());
    expect(invokeMock).toHaveBeenCalledWith('list_world_backups', { modpackId: 'pack' });
  });

  it('asks before restoring, then restores that backup', async () => {
    invokeMock.mockResolvedValueOnce([{ name: '2026-11-30_18-05-12.zip', bytes: 5 * 1024 * 1024 }]);
    render(<WorldBackups modpackId="pack" />);
    await waitFor(() => expect(screen.getByText(/5\.0 MB/)).toBeInTheDocument());

    fireEvent.click(screen.getByRole('button', { name: /worldBackups.restore/ }));
    expect(screen.getByText('worldBackups.confirm')).toBeInTheDocument();
    expect(invokeMock).toHaveBeenCalledTimes(1);

    invokeMock.mockResolvedValueOnce(undefined); // restore
    invokeMock.mockResolvedValueOnce([]); // reload
    fireEvent.click(screen.getByRole('button', { name: 'worldBackups.confirmButton' }));
    await waitFor(() => expect(toast.success).toHaveBeenCalledWith('worldBackups.restored'));
    expect(invokeMock).toHaveBeenCalledWith('restore_world_backup', { modpackId: 'pack', name: '2026-11-30_18-05-12.zip' });
  });

  it('explains why a restore was refused', async () => {
    invokeMock.mockResolvedValueOnce([{ name: '2026-11-30_18-05-12.zip', bytes: 1 }]);
    render(<WorldBackups modpackId="pack" />);
    await waitFor(() => screen.getByRole('button', { name: /worldBackups.restore/ }));
    fireEvent.click(screen.getByRole('button', { name: /worldBackups.restore/ }));
    invokeMock.mockRejectedValueOnce('WORLD_BACKUP_BUSY');
    invokeMock.mockResolvedValueOnce([]);
    fireEvent.click(screen.getByRole('button', { name: 'worldBackups.confirmButton' }));
    await waitFor(() => expect(toast.error).toHaveBeenCalledWith('worldBackups.errors.busy'));
  });
});

describe('worldBackups helpers', () => {
  it('reads the date from the backup name', () => {
    expect(backupDate('2026-11-30_18-05-12.zip')?.getFullYear()).toBe(2026);
    expect(backupDate('2026-11-30_18-05-12-2.zip')?.getMinutes()).toBe(5);
    expect(backupDate('other.zip')).toBeNull();
  });

  it('maps backend errors to translated keys that exist in en and es', () => {
    const keys = ['WORLD_BACKUP_NO_SPACE', 'WORLD_BACKUP_BUSY', 'WORLD_BACKUP_NOT_FOUND', 'boom'].map(worldBackupErrorKey);
    expect(keys).toEqual([
      'worldBackups.errors.noSpace',
      'worldBackups.errors.busy',
      'worldBackups.errors.notFound',
      'worldBackups.errors.generic',
    ]);
    for (const locale of [en, es] as Record<string, any>[]) {
      for (const key of keys) {
        const value = key.split('.').reduce((o, k) => o?.[k], locale);
        expect(value, key).toBeTruthy();
      }
      for (const key of ['title', 'desc', 'none', 'restore', 'confirm', 'confirmButton', 'restoring', 'restored', 'failed']) {
        expect(locale.worldBackups[key], key).toBeTruthy();
      }
      expect(locale.settings.worldBackups.title).toBeTruthy();
      expect(locale.progress.backingUpWorlds).toBeTruthy();
    }
  });
});

describe('listenWorldBackupFailed', () => {
  it('passes the modpack and a translated error key', async () => {
    const { listen } = await import('@tauri-apps/api/event');
    let handler: ((_e: { payload: unknown }) => void) | undefined;
    vi.mocked(listen).mockImplementationOnce(((_event: string, h: typeof handler) => {
      handler = h;
      return Promise.resolve(() => {});
    }) as unknown as typeof listen);
    const { listenWorldBackupFailed } = await import('../../../utils/worldBackups');
    const onFailed = vi.fn();
    await listenWorldBackupFailed(onFailed);
    expect(listen).toHaveBeenCalledWith('world-backup-failed', expect.any(Function));
    handler!({ payload: { modpackId: 'pack', error: 'WORLD_BACKUP_NO_SPACE' } });
    expect(onFailed).toHaveBeenCalledWith('pack', 'worldBackups.errors.noSpace');
  });
});
