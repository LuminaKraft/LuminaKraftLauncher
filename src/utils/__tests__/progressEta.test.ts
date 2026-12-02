import { describe, expect, it } from 'vitest';
import { progressPhase, reduceModpackProgress } from '../progressEta';
import type { ModpackState, ProgressInfo } from '../../types/launcher';

/** Freezes the whole tree: any in-place write throws in strict mode */
function deepFreeze<T>(value: T): T {
  if (value && typeof value === 'object') {
    Object.values(value as object).forEach(deepFreeze);
    Object.freeze(value);
  }
  return value;
}

const base: ModpackState = {
  installed: false,
  downloading: true,
  progress: { percentage: 0 },
  status: 'installing',
} as ModpackState;

/** Feeds `points` ([seconds, percentage, step]) through the reducer, one event each */
function run(points: Array<[number, number, string]>, start: ModpackState = base) {
  let state = start;
  const etas: Array<number | undefined> = [];
  for (const [sec, percentage, step] of points) {
    const next = reduceModpackProgress(state, { percentage, step } as ProgressInfo, 1_000_000 + sec * 1000);
    state = { ...state, progress: next.progress, progressHistory: next.progressHistory, lastEtaSeconds: next.lastEtaSeconds, phase: next.phase };
    etas.push(next.lastEtaSeconds);
  }
  return { state, etas };
}

describe('progressPhase', () => {
  it('groups the per-mod steps into one phase and ignores the network wait', () => {
    const mods = ['downloading_mod', 'mod_already_exists', 'mod_download_error', 'mod_unavailable', 'mod_in_overrides', 'file_already_exists'];
    expect(new Set(mods.map(s => progressPhase(s, 'x'))).size).toBe(1);
    expect(progressPhase('waiting_for_network', 'downloading_modpack')).toBe('downloading_modpack');
    expect(progressPhase('extracting_modpack', 'x')).not.toBe(progressPhase('downloading_mod', 'x'));
  });
});

describe('reduceModpackProgress', () => {
  it('does not mutate the previous state', () => {
    const frozen = deepFreeze({
      ...base,
      progress: { percentage: 30, step: 'downloading_mod' },
      progressHistory: [20, 22, 24, 26, 28, 30].map((p, i) => ({ percentage: p, timestamp: 1_000_000 + i * 2000 })),
      lastEtaSeconds: 100,
      phase: 'mods',
    } as ModpackState);
    // Would throw (strict mode) or corrupt `frozen` if the reducer wrote to it
    const next = reduceModpackProgress(frozen, { percentage: 32, step: 'downloading_mod' } as ProgressInfo, 1_000_000 + 12_000);
    expect(frozen.lastEtaSeconds).toBe(100);
    expect(frozen.progressHistory).toHaveLength(6);
    expect(next.lastEtaSeconds).toBeDefined();
    expect(next.lastEtaSeconds).not.toBe(100);
  });

  it('keeps a stable ETA at a steady rate', () => {
    // 1 % per second in one phase: with 40 % left the ETA is ~40 s
    const points: Array<[number, number, string]> = Array.from({ length: 30 }, (_, i) => [i, 20 + i, 'downloading_mod']);
    const { etas } = run(points);
    const last = etas[etas.length - 1]!;
    expect(last).toBeGreaterThan(40);
    expect(last).toBeLessThan(55);
  });

  it('estimates each phase from its own speed, not from the previous phase', () => {
    // Phase 1 crawls (0.5 %/s) and phase 2 runs at 5 %/s. Once phase 2 has its own samples,
    // the ETA must reflect 5 %/s (remaining / 5), not a blend with the slow phase.
    const slow: Array<[number, number, string]> = Array.from({ length: 20 }, (_, i) => [i, 11 + i * 0.5, 'extracting_modpack']);
    const fast: Array<[number, number, string]> = Array.from({ length: 6 }, (_, i) => [20 + i, 21 + i * 5 * 0.3, 'downloading_mod']);
    const { etas, state } = run([...slow, ...fast]);
    const finalPct = state.progress.percentage;
    const expected = ((100 - finalPct) / 1.5) ; // 1.5 % per second in the fast phase (5 * 0.3)
    const final = etas[etas.length - 1]!;
    expect(Math.abs(final - expected) / expected).toBeLessThan(0.35);
  });

  it('restarts the history when the phase changes', () => {
    const { state } = run([[0, 40, 'extracting_modpack'], [1, 41, 'extracting_modpack'], [2, 42, 'extracting_modpack'], [3, 50, 'downloading_mod']]);
    expect(state.progressHistory).toHaveLength(1);
  });

  it('does not restart for the network-wait message or per-mod step changes', () => {
    const { state } = run([[0, 40, 'downloading_mod'], [1, 41, 'mod_already_exists'], [2, 42, 'waiting_for_network'], [3, 43, 'downloading_mod']]);
    expect(state.progressHistory).toHaveLength(4);
  });

  it('never jumps by more than 50 % between consecutive ETAs inside a phase', () => {
    // Bursty progress inside one phase (bursts and pauses)
    const points: Array<[number, number, string]> = [];
    let pct = 20;
    for (let s = 0; s < 60; s++) {
      pct += s % 10 < 3 ? 2.5 : 0.1;
      points.push([s, pct, 'downloading_mod']);
    }
    const { etas } = run(points);
    const known = etas.filter((e): e is number => e !== undefined);
    expect(known.length).toBeGreaterThan(10);
    for (let i = 1; i < known.length; i++) {
      expect(Math.abs(known[i] - known[i - 1]) / known[i - 1]).toBeLessThan(0.5);
    }
  });

  it('keeps the percentage from going backwards outside the mod phase', () => {
    const { state } = run([[0, 50, 'extracting_modpack'], [1, 45, 'extracting_modpack']]);
    expect(state.progress.percentage).toBe(50);
  });
});
