import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BOOT_CAP_MS, MIN_BRAND_MS, OPEN_MS, WATCHDOG_MS, initBootIntro, markBootReady } from '../bootIntro';

const root = document.documentElement;
const curtain = () => document.getElementById('boot-curtain');

function mockReducedMotion(reduce: boolean) {
  window.matchMedia = vi.fn().mockReturnValue({ matches: reduce }) as unknown as typeof window.matchMedia;
}

describe('bootIntro', () => {
  beforeEach(() => {
    vi.useFakeTimers();
    localStorage.clear();
    mockReducedMotion(false);
    document.body.innerHTML = '<div id="boot-curtain"></div>';
    root.dataset.intro = 'wait';
    delete root.dataset.motion;
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('keeps the curtain closed until the app is ready', () => {
    initBootIntro();
    vi.advanceTimersByTime(BOOT_CAP_MS - 1);
    expect(root.dataset.intro).toBe('wait');
    expect(curtain()).not.toBeNull();
  });

  it('waits for the minimum brand time even when the app is ready at once', () => {
    initBootIntro();
    markBootReady();
    vi.advanceTimersByTime(MIN_BRAND_MS - 1);
    expect(root.dataset.intro).toBe('wait');
    vi.advanceTimersByTime(1);
    expect(root.dataset.intro).toBe('open');
  });

  it('opens as soon as the app is ready once the minimum has passed, then removes the curtain', () => {
    initBootIntro();
    vi.advanceTimersByTime(MIN_BRAND_MS);
    expect(root.dataset.intro).toBe('wait');
    markBootReady();
    expect(root.dataset.intro).toBe('open');
    vi.advanceTimersByTime(OPEN_MS);
    expect(root.dataset.intro).toBe('done');
    expect(curtain()).toBeNull();
  });

  it('opens by itself after the cap when the app never reports ready', () => {
    initBootIntro();
    vi.advanceTimersByTime(BOOT_CAP_MS);
    expect(root.dataset.intro).toBe('open');
    vi.advanceTimersByTime(OPEN_MS);
    expect(curtain()).toBeNull();
  });

  it('finishes on click', () => {
    initBootIntro();
    window.dispatchEvent(new MouseEvent('click'));
    expect(root.dataset.intro).toBe('done');
    expect(curtain()).toBeNull();
  });

  it('finishes on Escape but ignores other keys', () => {
    initBootIntro();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a' }));
    expect(root.dataset.intro).toBe('wait');
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
    expect(root.dataset.intro).toBe('done');
  });

  it('skips the curtain when animations are disabled in settings', () => {
    localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify({ enableAnimations: false }));
    initBootIntro();
    expect(root.dataset.intro).toBe('done');
    expect(root.dataset.motion).toBe('off');
    expect(curtain()).toBeNull();
  });

  it('skips the curtain in low power mode', () => {
    localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify({ lowPowerMode: true }));
    initBootIntro();
    expect(root.dataset.intro).toBe('done');
  });

  it('skips the curtain with prefers-reduced-motion', () => {
    mockReducedMotion(true);
    initBootIntro();
    expect(root.dataset.intro).toBe('done');
    expect(curtain()).toBeNull();
  });

  it('survives unreadable settings', () => {
    localStorage.setItem('LuminaKraftLauncher_settings', '{not json');
    initBootIntro();
    expect(root.dataset.intro).toBe('wait');
  });

  it('finishes when the window is hidden', () => {
    initBootIntro();
    Object.defineProperty(document, 'hidden', { configurable: true, value: true });
    document.dispatchEvent(new Event('visibilitychange'));
    Object.defineProperty(document, 'hidden', { configurable: true, value: false });
    expect(root.dataset.intro).toBe('done');
  });

  it('never outlives the watchdog', () => {
    initBootIntro();
    vi.advanceTimersByTime(WATCHDOG_MS);
    expect(root.dataset.intro).toBe('done');
    expect(curtain()).toBeNull();
  });

  it('plays once: a late ready after done changes nothing', () => {
    initBootIntro();
    window.dispatchEvent(new MouseEvent('click'));
    markBootReady();
    expect(root.dataset.intro).toBe('done');
  });
});
