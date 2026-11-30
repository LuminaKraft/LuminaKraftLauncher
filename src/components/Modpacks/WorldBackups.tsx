import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { Archive, Loader2, RotateCcw } from 'lucide-react';
import toast from 'react-hot-toast';
import {
  backupDate,
  listWorldBackups,
  restoreWorldBackup,
  worldBackupErrorKey,
  type WorldBackup,
} from '../../utils/worldBackups';

interface WorldBackupsProps {
  modpackId: string;
}

/**
 * Modpack options → world backups made before updates/reinstalls, with "Restore".
 * Restoring keeps the current worlds as saves.before-restore-<date> (nothing is deleted).
 */
export function WorldBackups({ modpackId }: WorldBackupsProps) {
  const { t, i18n } = useTranslation();
  const [backups, setBackups] = useState<WorldBackup[] | null>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const [restoring, setRestoring] = useState(false);

  const load = useCallback(() => {
    listWorldBackups(modpackId)
      .then(setBackups)
      .catch(() => setBackups([]));
  }, [modpackId]);

  useEffect(load, [load]);

  const restore = async (name: string) => {
    setRestoring(true);
    try {
      await restoreWorldBackup(modpackId, name);
      toast.success(t('worldBackups.restored'));
      setConfirming(null);
    } catch (err) {
      toast.error(t(worldBackupErrorKey(err)));
    } finally {
      setRestoring(false);
      load();
    }
  };

  const label = (backup: WorldBackup) => {
    const date = backupDate(backup.name);
    const when = date ? date.toLocaleString(i18n.language) : backup.name;
    return `${when} · ${(backup.bytes / (1024 * 1024)).toFixed(1)} MB`;
  };

  return (
    <div>
      <div className="flex items-center gap-2 mb-1">
        <Archive className="w-4 h-4 text-lumina-400" />
        <span className="text-white font-medium">{t('worldBackups.title')}</span>
      </div>
      <p className="text-dark-400 text-xs mb-2">{t('worldBackups.desc')}</p>
      {backups === null ? (
        <Loader2 className="w-4 h-4 animate-spin text-dark-400" />
      ) : backups.length === 0 ? (
        <p className="text-dark-400 text-sm">{t('worldBackups.none')}</p>
      ) : (
        <ul className="space-y-2">
          {backups.map((backup) => (
            <li key={backup.name} className="rounded-lg border border-dark-600 bg-dark-800 p-2 text-sm">
              <div className="flex items-center justify-between gap-2">
                <span className="text-dark-200">{label(backup)}</span>
                {confirming !== backup.name && (
                  <button
                    type="button"
                    onClick={() => setConfirming(backup.name)}
                    disabled={restoring}
                    className="inline-flex items-center gap-1 px-2 py-1 bg-dark-700 hover:bg-dark-600 text-dark-200 rounded-lg disabled:opacity-60"
                  >
                    <RotateCcw className="w-3.5 h-3.5" />
                    {t('worldBackups.restore')}
                  </button>
                )}
              </div>
              {confirming === backup.name && (
                <div className="mt-2">
                  <p className="text-dark-300 text-xs">{t('worldBackups.confirm')}</p>
                  <div className="flex gap-2 mt-2">
                    <button
                      type="button"
                      onClick={() => restore(backup.name)}
                      disabled={restoring}
                      className="px-3 py-1 bg-orange-600 hover:bg-orange-700 text-white rounded-lg disabled:opacity-60"
                    >
                      {restoring ? t('worldBackups.restoring') : t('worldBackups.confirmButton')}
                    </button>
                    <button
                      type="button"
                      onClick={() => setConfirming(null)}
                      disabled={restoring}
                      className="px-3 py-1 bg-dark-700 hover:bg-dark-600 text-dark-200 rounded-lg"
                    >
                      {t('app.cancel')}
                    </button>
                  </div>
                </div>
              )}
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}

export default WorldBackups;
