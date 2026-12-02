import { invoke } from '@tauri-apps/api/core';
import type { Tier } from '../types/launcher';

/** One tier of an installed modpack (`get_instance_tiers`) */
export interface TierOption {
  id: Tier;
  disabledCount: number;
}

export interface InstanceTiers {
  tiers: TierOption[];
  current: Tier | null;
  default: Tier;
}

/** `null` when the modpack has no tiers */
export function getInstanceTiers(modpackId: string): Promise<InstanceTiers | null> {
  return invoke<InstanceTiers | null>('get_instance_tiers', { modpackId });
}

export function setInstanceTier(modpackId: string, tier: Tier): Promise<void> {
  return invoke('set_instance_tier', { modpackId, tier });
}

/**
 * Tier suggested for a PC by its total RAM (MB). Under 6 GB low, 6 to 12 GB medium, above
 * that high; falls back to the best tier the modpack actually has.
 */
export function suggestTier(totalRamMb: number, available: readonly Tier[]): Tier | null {
  if (available.length === 0) return null;
  const wanted: Tier = totalRamMb < 6144 ? 'low' : totalRamMb <= 12288 ? 'medium' : 'high';
  if (available.includes(wanted)) return wanted;
  const order: Tier[] = ['low', 'medium', 'high'];
  // Nearest available one, preferring the lighter on a tie
  return [...available].sort(
    (a, b) =>
      Math.abs(order.indexOf(a) - order.indexOf(wanted)) - Math.abs(order.indexOf(b) - order.indexOf(wanted)) ||
      order.indexOf(a) - order.indexOf(b),
  )[0];
}

/** i18n key for an error from `set_instance_tier` */
export function tierErrorKey(error: unknown): string {
  const text = String(error instanceof Error ? error.message : error);
  if (text.includes('TIER_BUSY')) return 'tiers.errors.busy';
  if (text.includes('TIER_UNAVAILABLE')) return 'tiers.errors.unavailable';
  return 'tiers.errors.generic';
}
