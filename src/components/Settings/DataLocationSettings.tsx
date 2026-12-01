import React, { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';
import { relaunch } from '@tauri-apps/plugin-process';
import { FolderOpen, RotateCcw, Loader2 } from 'lucide-react';
import toast from 'react-hot-toast';

interface DataLocation {
  current: string;
  default: string;
  nextStart: string;
  isCustom: boolean;
  /** Saved folder that was not found at start (the default one is in use) */
  missing?: string | null;
}

/**
 * Lets the player move the launcher data (instances, Minecraft files) to another folder,
 * e.g. when the Windows user name has accents or the system disk is full.
 * The data is copied first (only into a folder without launcher data) and the launcher
 * restarts right away, so nothing played in the old folder is left behind.
 */
const DataLocationSettings: React.FC = () => {
  const { t } = useTranslation();
  const [location, setLocation] = useState<DataLocation | null>(null);
  const [isMoving, setIsMoving] = useState(false);

  const load = () => {
    invoke<DataLocation>('get_data_location')
      .then(setLocation)
      .catch(error => console.error('Could not read data location:', error));
  };

  useEffect(load, []);

  const changeTo = async (path: string | null) => {
    setIsMoving(true);
    const loading = toast.loading(t('settings.dataLocation.copying'));
    try {
      const bytes = await invoke<number>('set_data_location', { path });
      toast.success(
        t('settings.dataLocation.changed', { size: (bytes / 1024 / 1024 / 1024).toFixed(1) }),
        { id: loading, duration: 10000 }
      );
      // Restart now: until then the launcher still uses the old folder (installs and
      // launches stay blocked in the backend), so nothing ends up only in the old copy
      setTimeout(() => {
        relaunch().catch(error => {
          console.error('Could not restart after changing the data folder:', error);
          toast.error(t('settings.dataLocation.restartManually'), { duration: 30000 });
        });
      }, 2000);
    } catch (error) {
      const message = String(error);
      const key = message.includes('DATA_LOCATION_BUSY') ? 'busy'
        : message.includes('DATA_LOCATION_NOT_EMPTY') ? 'notEmpty'
        : message.includes('DATA_LOCATION_INVALID') ? 'invalid'
        : 'failed';
      toast.error(t(`settings.dataLocation.${key}`, { details: message }), { id: loading, duration: 10000 });
      setIsMoving(false);
    }
  };

  const pickFolder = async () => {
    const selected = await open({ directory: true, multiple: false, title: t('settings.dataLocation.pick') });
    if (typeof selected === 'string' && selected) {
      await changeTo(selected);
    }
  };

  if (!location) return null;
  const pendingRestart = location.nextStart !== location.current;

  return (
    <div className="space-y-3">
      <p className="text-dark-300 text-sm">{t('settings.dataLocation.description')}</p>
      <div className="bg-dark-800/60 rounded-lg px-3 py-2 font-mono text-xs text-dark-200 break-all">
        {location.current}
      </div>
      {location.missing && (
        <p className="text-amber-400 text-sm">
          {t('settings.dataLocation.missing', { path: location.missing })}
        </p>
      )}
      {pendingRestart && (
        <p className="text-amber-400 text-sm">
          {t('settings.dataLocation.restartNeeded', { path: location.nextStart })}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <button onClick={pickFolder} disabled={isMoving} className="btn-secondary flex items-center space-x-2">
          {isMoving ? <Loader2 className="w-4 h-4 animate-spin" /> : <FolderOpen className="w-4 h-4" />}
          <span>{t('settings.dataLocation.change')}</span>
        </button>
        {(location.isCustom || location.nextStart !== location.default) && (
          <button onClick={() => changeTo(null)} disabled={isMoving} className="btn-secondary flex items-center space-x-2">
            <RotateCcw className="w-4 h-4" />
            <span>{t('settings.dataLocation.reset')}</span>
          </button>
        )}
      </div>
      <p className="text-dark-400 text-xs">{t('settings.dataLocation.note')}</p>
    </div>
  );
};

export default DataLocationSettings;
