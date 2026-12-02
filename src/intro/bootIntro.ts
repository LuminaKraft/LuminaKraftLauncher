/**
 * Startup intro: a brand curtain painted by index.html (before React exists) that
 * opens once the app has finished booting.
 *
 * State lives in `<html data-intro>`: "wait" (curtain closed) -> "open" (panels
 * sliding out, entrance cascade runs) -> "done" (curtain removed from the DOM).
 * Removing the curtain is what makes the intro play once per process.
 */

const SETTINGS_KEY = 'LuminaKraftLauncher_settings';
/** Longest the curtain waits for the app before opening anyway. */
export const BOOT_CAP_MS = 1200;
/** Must be a little longer than the panel transition in index.html (350 ms). */
export const OPEN_MS = 400;
/** Last resort: never leave the curtain over the app. */
export const WATCHDOG_MS = 3000;

const SKIP_KEYS = new Set(['Escape', 'Enter', ' ']);

/** Same rule as AnimationContext, but readable before React mounts. */
function motionEnabled(): boolean {
  try {
    if (window.matchMedia?.('(prefers-reduced-motion: reduce)').matches) return false;
    const saved = localStorage.getItem(SETTINGS_KEY);
    if (!saved) return true;
    const settings = JSON.parse(saved) as { enableAnimations?: boolean; lowPowerMode?: boolean };
    return settings.enableAnimations !== false && !settings.lowPowerMode;
  } catch {
    return true;
  }
}

interface BootIntro {
  markReady: () => void;
}

let current: BootIntro | null = null;

export function initBootIntro(): BootIntro {
  const root = document.documentElement;
  const curtain = document.getElementById('boot-curtain');
  const timers: number[] = [];
  let state: 'wait' | 'open' | 'done' = 'wait';

  const cleanup = () => {
    timers.forEach(window.clearTimeout);
    window.removeEventListener('click', skip, true);
    window.removeEventListener('keydown', onKey, true);
    document.removeEventListener('visibilitychange', onVisibility);
  };

  function finish() {
    if (state === 'done') return;
    state = 'done';
    cleanup();
    curtain?.remove();
    root.dataset.intro = 'done';
  }

  function open() {
    if (state !== 'wait') return;
    state = 'open';
    root.dataset.intro = 'open';
    timers.push(window.setTimeout(finish, OPEN_MS));
  }

  function skip() {
    finish();
  }

  function onKey(event: KeyboardEvent) {
    if (SKIP_KEYS.has(event.key)) finish();
  }

  function onVisibility() {
    if (document.hidden) finish();
  }

  const instance: BootIntro = { markReady: open };
  current = instance;

  if (!curtain || !motionEnabled()) {
    root.dataset.motion = 'off';
    finish();
    return instance;
  }

  window.addEventListener('click', skip, true);
  window.addEventListener('keydown', onKey, true);
  document.addEventListener('visibilitychange', onVisibility);
  timers.push(window.setTimeout(open, BOOT_CAP_MS));
  timers.push(window.setTimeout(finish, WATCHDOG_MS));
  return instance;
}

/** Called by the app when startup is complete (data loaded, cached or failed). */
export function markBootReady(): void {
  current?.markReady();
}
