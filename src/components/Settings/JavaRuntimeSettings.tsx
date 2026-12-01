import React, { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import toast from 'react-hot-toast';
import {
  type JavaRuntimeInfo,
  type JavaRuntimeProgress,
  describeInstalled,
  progressPercent,
  totalMegabytes,
} from '../../utils/javaRuntime';

interface JavaRuntimeSettingsProps {
  /** "Use Eclipse Temurin Java" (part of the settings form, saved with Save) */
  enabled: boolean;
  onEnabledChange: (_enabled: boolean) => void;
}

/**
 * Eclipse Temurin option: the toggle, what is installed, live download progress and
 * "Delete Temurin". Temurin downloads on the next launch; that launch uses the standard Java.
 */
const JavaRuntimeSettings: React.FC<JavaRuntimeSettingsProps> = ({ enabled, onEnabledChange }) => {
  const { t } = useTranslation();
  const [info, setInfo] = useState<JavaRuntimeInfo>({ installed: [], downloading: [] });
  const [progress, setProgress] = useState<Record<string, JavaRuntimeProgress>>({});
  const [confirmingRemove, setConfirmingRemove] = useState(false);
  const [removing, setRemoving] = useState(false);

  const refresh = useCallback(async () => {
    try {
      setInfo(await invoke<JavaRuntimeInfo>('get_java_runtime_info'));
    } catch (error) {
      console.error('Failed to read Java runtime info:', error);
    }
  }, []);

  useEffect(() => {
    void refresh();
    const unlisteners: Array<Promise<() => void>> = [
      listen<JavaRuntimeProgress>('java-runtime-progress', (event) => {
        const p = event.payload;
        if (p?.component) setProgress((prev) => ({ ...prev, [p.component]: p }));
      }),
      listen<{ component?: string }>('java-runtime-ready', (event) => {
        const component = event.payload?.component;
        if (component) setProgress((prev) => { const next = { ...prev }; delete next[component]; return next; });
        void refresh();
      }),
      listen<{ component?: string }>('java-runtime-failed', (event) => {
        const component = event.payload?.component;
        if (component) setProgress((prev) => { const next = { ...prev }; delete next[component]; return next; });
        void refresh();
      }),
    ];
    return () => {
      unlisteners.forEach((p) => { void p.then((unlisten) => unlisten()); });
    };
  }, [refresh]);

  const handleRemove = async () => {
    setRemoving(true);
    try {
      await invoke<number>('remove_java_runtimes');
      setConfirmingRemove(false);
      await refresh();
    } catch (error) {
      const message = String((error as { message?: string })?.message ?? error);
      toast.error(message.includes('BUSY') ? t('settings.javaRuntime.busy') : message);
    } finally {
      setRemoving(false);
    }
  };

  const downloads = Object.values(progress);
  const sizeMb = totalMegabytes(info.installed);

  return (
    <div>
      <div className="flex items-center justify-between">
        <div className="flex-1 pr-4">
          <label htmlFor="java-temurin-toggle" className="block text-dark-300 text-sm font-medium mb-1">
            {t('settings.javaRuntime.temurin')}
          </label>
          <p className="text-dark-400 text-xs">{t('settings.javaRuntime.temurinDesc')}</p>
        </div>
        <label className="relative inline-flex items-center cursor-pointer">
          <input
            id="java-temurin-toggle"
            type="checkbox"
            checked={enabled}
            onChange={(e) => onEnabledChange(e.target.checked)}
            className="sr-only peer"
          />
          <div className="w-11 h-6 bg-dark-600 peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-lumina-300/20 rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-lumina-600"></div>
        </label>
      </div>

      {downloads.map((d) => (
        <p key={d.component} className="text-dark-300 text-xs mt-2" role="status">
          {t('settings.javaRuntime.downloading', { major: d.major, percent: progressPercent(d) })}
        </p>
      ))}

      {info.installed.length > 0 && (
        <div className="mt-2 space-y-2">
          <p className="text-dark-400 text-xs">
            {t('settings.javaRuntime.installed', { list: describeInstalled(info.installed) })}
          </p>
          {confirmingRemove ? (
            <div className="flex flex-wrap items-center gap-2">
              <span className="text-dark-300 text-xs">{t('settings.javaRuntime.removeConfirm')}</span>
              <button type="button" onClick={handleRemove} disabled={removing} className="btn-secondary text-xs py-1 px-3">
                {t('common.confirm')}
              </button>
              <button type="button" onClick={() => setConfirmingRemove(false)} disabled={removing} className="btn-secondary text-xs py-1 px-3">
                {t('common.cancel')}
              </button>
            </div>
          ) : (
            <button type="button" onClick={() => setConfirmingRemove(true)} className="btn-secondary text-xs py-1 px-3">
              {t('settings.javaRuntime.remove', { size: sizeMb })}
            </button>
          )}
        </div>
      )}
    </div>
  );
};

export default JavaRuntimeSettings;
