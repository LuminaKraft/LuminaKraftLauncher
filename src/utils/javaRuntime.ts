import { listen } from '@tauri-apps/api/event';

export interface InstalledJavaRuntime {
  component: string;
  major: number;
  release: string;
  bytes: number;
}

export interface JavaRuntimeInfo {
  installed: InstalledJavaRuntime[];
  downloading: string[];
}

export interface JavaRuntimeProgress {
  component: string;
  major: number;
  downloaded: number;
  total: number;
}

export function progressPercent(progress: Pick<JavaRuntimeProgress, 'downloaded' | 'total'>): number {
  if (!progress.total || progress.total <= 0) return 0;
  return Math.max(0, Math.min(100, Math.floor((progress.downloaded / progress.total) * 100)));
}

/** Size in whole MB for the "Delete Temurin (N MB)" button */
export function totalMegabytes(installed: InstalledJavaRuntime[]): number {
  const bytes = installed.reduce((sum, r) => sum + (r.bytes || 0), 0);
  return Math.round(bytes / (1024 * 1024));
}

/** "Java 8 (jdk8u514-b01), Java 21 (jdk-21.0.13.1+2)" */
export function describeInstalled(installed: InstalledJavaRuntime[]): string {
  return [...installed]
    .sort((a, b) => a.major - b.major)
    .map((r) => (r.release ? `Java ${r.major} (${r.release})` : `Java ${r.major}`))
    .join(', ');
}

let failureShown = false;

/** Test helper */
export function resetJavaRuntimeFailureNotice(): void {
  failureShown = false;
}

/**
 * Calls `onFailed` the first time a Temurin download fails in this launcher session
 * (the game already launched with the standard Java; the next launch retries).
 */
export function listenJavaRuntimeFailed(onFailed: () => void): Promise<() => void> {
  return listen('java-runtime-failed', () => {
    if (failureShown) return;
    failureShown = true;
    onFailed();
  });
}
