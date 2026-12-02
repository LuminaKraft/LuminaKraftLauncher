/**
 * Startup intro: a brand curtain rendered by index.html before React mounts. It
 * opens once the app reports it has finished booting (`markBootReady`, called from
 * App.tsx when LauncherContext sets `bootReady`).
 *
 * State lives in `<html data-intro>`: "wait" (curtain closed) -> "open" (panels
 * sliding out, entrance cascade runs, see `.enter-*` in App.css) -> "done" (curtain
 * removed from the DOM). `initBootIntro` runs once from main.tsx, so the intro plays
 * once per page load; reloading the webview plays it again.
 */

const SETTINGS_KEY = 'LuminaKraftLauncher_settings';
/** Shortest time the closed curtain stays up, so the logo is readable even with a warm cache. */
export const MIN_BRAND_MS = 800;
/** Longest the curtain waits for `markBootReady` before opening anyway. */
export const BOOT_CAP_MS = 1200;
/** Panel transition in index.html is 600 ms; this adds a 50 ms margin before removal. */
export const OPEN_MS = 650;
/** Hard limit: removes the curtain even if `open` or its timer failed. Keep above BOOT_CAP_MS + OPEN_MS. */
export const WATCHDOG_MS = 3000;

const SKIP_KEYS = new Set(['Escape', 'Enter', ' ']);

/**
 * Same rule as `animationsEnabled` in contexts/AnimationContext.tsx. It reads
 * localStorage directly because React has not mounted yet.
 */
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
  let appReady = false;
  let minElapsed = false;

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

  /** Opens once the app is ready and the logo has been up for MIN_BRAND_MS. */
  function openIfReady() {
    if (appReady && minElapsed) open();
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

  const instance: BootIntro = {
    markReady: () => {
      appReady = true;
      openIfReady();
    },
  };
  current = instance;

  if (!curtain || !motionEnabled()) {
    // index.html hides the curtain from the first paint when data-motion is "off"
    root.dataset.motion = 'off';
    finish();
    return instance;
  }

  // Capture phase so a skip works even if the app stops propagation. Only Esc, Enter and
  // Space skip, so typing or shortcuts do not. Hidden windows throttle timers, so they
  // finish at once instead of freezing mid-animation.
  window.addEventListener('click', skip, true);
  window.addEventListener('keydown', onKey, true);
  document.addEventListener('visibilitychange', onVisibility);
  timers.push(window.setTimeout(() => {
    minElapsed = true;
    openIfReady();
  }, MIN_BRAND_MS));
  timers.push(window.setTimeout(open, BOOT_CAP_MS));
  timers.push(window.setTimeout(finish, WATCHDOG_MS));
  return instance;
}

/** Called by the app when startup is complete (data loaded, cached or failed). */
export function markBootReady(): void {
  current?.markReady();
}
