import { translateInstallPolicyError } from '../../utils/backendMessages';
import { useCallback, useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { Gauge, Loader2 } from 'lucide-react';
import toast from 'react-hot-toast';
import type { Tier } from '../../types/launcher';
import { getInstanceTiers, setInstanceTier, suggestTier, tierErrorKey, type InstanceTiers } from '../../utils/tiers';

interface TierSelectorProps {
  modpackId: string;
  /** Only an installed modpack has tiers to switch */
  installed: boolean;
  /** Game running or install in progress: the switch is refused by the backend then */
  disabled?: boolean;
  /** Changes when an install/update finishes, so the list is read again */
  reloadKey?: string;
}

/**
 * Tier ("gama") of an installed modpack that ships a luminakraft-tiers.json. Hidden for
 * modpacks without tiers. Switching only renames mods, so it is instant.
 */
export function TierSelector({ modpackId, installed, disabled = false, reloadKey }: TierSelectorProps) {
  const { t } = useTranslation();
  const [info, setInfo] = useState<InstanceTiers | null>(null);
  const [totalRamMb, setTotalRamMb] = useState<number | null>(null);
  const [switching, setSwitching] = useState<Tier | null>(null);

  const load = useCallback(async () => {
    if (!installed) {
      setInfo(null);
      return;
    }
    try {
      setInfo(await getInstanceTiers(modpackId));
    } catch {
      setInfo(null);
    }
  }, [modpackId, installed, reloadKey]); // reloadKey re-runs the load after an update

  useEffect(() => {
    void load();
  }, [load]);

  // Total RAM does not change: ask once, and only for a modpack that has tiers
  const hasTiers = info !== null;
  useEffect(() => {
    if (!hasTiers) return;
    invoke<number>('get_system_memory')
      .then(bytes => setTotalRamMb(bytes / (1024 * 1024)))
      .catch(() => setTotalRamMb(null));
  }, [hasTiers]);

  const suggested = info && totalRamMb !== null ? suggestTier(totalRamMb, info.tiers.map(x => x.id)) : null;

  if (!info || info.tiers.length < 2) return null;

  const select = async (tier: Tier) => {
    if (switching || tier === info.current) return;
    setSwitching(tier);
    // Optimistic: show the new tier now, put the old one back if it fails
    const before = info;
    setInfo({ ...info, current: tier });
    try {
      await setInstanceTier(modpackId, tier);
      toast.success(t('tiers.changed', { tier: t(`tiers.${tier}`) }));
    } catch (err) {
      setInfo(before);
      toast.error(translateInstallPolicyError(err, t) ?? t(tierErrorKey(err)));
    } finally {
      setSwitching(null);
    }
  };

  const active = info.current ?? info.default;

  return (
    <div className="rounded-lg bg-surface-raised p-4">
      <div className="mb-1 flex items-center gap-2">
        <Gauge className="h-4 w-4 text-lumina-400" />
        <span className="font-medium text-fg">{t('tiers.title')}</span>
      </div>
      <p className="mb-3 text-xs text-fg-secondary">{t('tiers.description')}</p>
      <div className="space-y-2">
        {info.tiers.map(option => {
          const isActive = option.id === active;
          return (
            <button
              key={option.id}
              type="button"
              aria-pressed={isActive}
              disabled={disabled || switching !== null}
              onClick={() => void select(option.id)}
              className={`flex w-full items-center justify-between rounded-md px-3 py-2 text-left text-sm transition-colors disabled:opacity-60 ${
                isActive ? 'bg-primary text-fg' : 'bg-surface text-fg-secondary hover:text-fg'
              }`}
            >
              <span className="flex flex-col">
                <span className="font-medium">{t(`tiers.${option.id}`)}</span>
                <span className="text-xs opacity-80">
                  {option.disabledCount > 0 ? t('tiers.disabledMods', { count: option.disabledCount }) : t('tiers.allOn')}
                </span>
              </span>
              <span className="flex items-center gap-2 text-xs">
                {suggested === option.id && <span className="rounded bg-green-500/20 px-1.5 py-0.5 text-green-400">{t('tiers.suggested')}</span>}
                {switching === option.id && <Loader2 className="h-4 w-4 animate-spin" />}
              </span>
            </button>
          );
        })}
      </div>
    </div>
  );
}
