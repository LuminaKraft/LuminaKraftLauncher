/**
 * Whether the 5-minute background data refresh should run on this tick.
 * Skipped while a game is running (the launcher refreshes when it closes)
 * and while the window is hidden (minimized or in the tray).
 */
export function shouldRunPeriodicRefresh(
  playingCount: number,
  visibilityState: Document['visibilityState'] | undefined,
): boolean {
  return playingCount <= 0 && visibilityState !== 'hidden';
}
