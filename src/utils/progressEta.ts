import type { ModpackState, ProgressHistoryEntry, ProgressInfo } from '../types/launcher';

/** Steps the backend emits once per mod/file inside the same download phase */
const MOD_STEPS = new Set([
  'downloading_mod',
  'mod_already_exists',
  'mod_download_error',
  'mod_unavailable',
  'mod_in_overrides',
  'file_already_exists',
  'file_download_error',
  'file_unavailable',
  'file_in_overrides',
]);

/**
 * The phase a progress event belongs to. Each phase advances at its own speed, so the ETA is
 * estimated inside one phase only. Per-mod steps count as one phase, and the "waiting for the
 * network" message keeps whatever phase was running.
 */
export function progressPhase(step: string | undefined, previous: string): string {
  if (!step) return previous;
  if (step === 'waiting_for_network') return previous;
  return MOD_STEPS.has(step) ? 'mods' : step;
}

export interface ProgressUpdate {
  progress: ProgressInfo;
  progressHistory: ProgressHistoryEntry[];
  /** ETA in seconds, kept to smooth the next estimate */
  lastEtaSeconds?: number;
  /** The phase the history belongs to */
  phase: string;
}

const HISTORY_SIZE = 20;
const WINDOW_SIZE = 10;
const MIN_SAMPLES = 5;
const MIN_WINDOW_SECONDS = 2;
const MIN_PROGRESS_IN_WINDOW = 0.5;
const MAX_ETA_SECONDS = 1800;
/** Weight of the previous ETA when smoothing (the rest comes from the new estimate) */
const SMOOTHING = 0.7;

function formatEta(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const rest = Math.floor(seconds % 60);
  return minutes > 0 ? `${minutes}m ${rest}s` : `${rest}s`;
}

/**
 * Next progress/ETA fields for a modpack, from its previous state and a new backend event.
 * Pure: it returns new values and never writes to `current`.
 */
export function reduceModpackProgress(
  current: ModpackState | undefined,
  newProgress: ProgressInfo,
  now: number,
): ProgressUpdate {
  const currentProgress = current?.progress;
  const previousPhase = current?.phase ?? '';
  const phase = progressPhase(newProgress.step, previousPhase);
  const samePhase = phase === previousPhase;

  // A new phase has a different speed: start its history and smoothing from scratch
  const previousHistory = samePhase ? current?.progressHistory ?? [] : [];
  const progressHistory = [...previousHistory.slice(-(HISTORY_SIZE - 1)), { percentage: newProgress.percentage, timestamp: now }];
  const previousEta = samePhase ? current?.lastEtaSeconds : undefined;

  let eta = '';
  let lastEtaSeconds = previousEta;
  if (progressHistory.length >= MIN_SAMPLES && newProgress.percentage > 10 && newProgress.percentage < 95) {
    const window = progressHistory.slice(-Math.min(WINDOW_SIZE, progressHistory.length));
    const oldest = window[0];
    const newest = window[window.length - 1];
    const timeElapsed = (newest.timestamp - oldest.timestamp) / 1000;
    const progressMade = newest.percentage - oldest.percentage;

    if (progressMade > MIN_PROGRESS_IN_WINDOW && timeElapsed > MIN_WINDOW_SECONDS) {
      let estimate = ((100 - newProgress.percentage) * timeElapsed) / progressMade;
      if (previousEta) {
        estimate = previousEta * SMOOTHING + estimate * (1 - SMOOTHING);
      }
      if (estimate < MAX_ETA_SECONDS) {
        eta = formatEta(estimate);
      }
      lastEtaSeconds = estimate;
    }
  }

  // The percentage never goes backwards, except while mods download (the count can fall back)
  let percentage = newProgress.percentage;
  if (currentProgress && newProgress.percentage > 5) {
    const isModDownloadPhase =
      newProgress.step?.includes('downloading_mod') ||
      newProgress.step?.includes('preparing_mod_downloads') ||
      newProgress.generalMessage?.includes('downloadingMods') ||
      (newProgress.percentage >= 75 && newProgress.percentage <= 95);
    if (!isModDownloadPhase) {
      percentage = Math.max(currentProgress.percentage, newProgress.percentage);
    }
  }

  return {
    progress: {
      ...newProgress,
      percentage,
      // Keep the last ETA and message when the new event has none (avoids visual jumps)
      eta: eta || currentProgress?.eta || '',
      generalMessage: newProgress.generalMessage || currentProgress?.generalMessage || '',
      detailMessage: newProgress.detailMessage || '',
    },
    progressHistory,
    lastEtaSeconds,
    phase,
  };
}
