/**
 * Default RAM for Minecraft based on the player's PC: half of the installed memory,
 * rounded down to 512 MB, between 2 GB and 8 GB. The old fixed 4 GB froze 4 GB laptops.
 */
export const MIN_AUTO_RAM_MB = 2048;
export const MAX_AUTO_RAM_MB = 8192;

/** Memory left for Windows and other programs when checking if a choice fits */
export const OS_RESERVE_MB = 1536;

export function automaticRamMb(systemBytes: number): number {
  if (!Number.isFinite(systemBytes) || systemBytes <= 0) return 4096;
  const systemMb = systemBytes / 1024 / 1024;
  const half = Math.floor(systemMb / 2 / 512) * 512;
  return Math.min(MAX_AUTO_RAM_MB, Math.max(MIN_AUTO_RAM_MB, half));
}

/** True when giving `ramMb` to Minecraft would leave the system without memory */
export function ramExceedsSystem(ramMb: number, systemBytes: number): boolean {
  if (!Number.isFinite(systemBytes) || systemBytes <= 0) return false;
  const systemMb = systemBytes / 1024 / 1024;
  return ramMb > systemMb - OS_RESERVE_MB;
}
