import { describe, it, expect, vi, beforeEach, afterEach } from 'vitest';
import { render } from '@testing-library/react';
import type { UserSettings } from '../../types/launcher';
import en from '../../locales/en/common.json';
import es from '../../locales/es/common.json';

// Test LauncherContext: only userSettings is read by AnimationProvider
let mockSettings: Partial<UserSettings> = {};
vi.mock('../LauncherContext', () => ({
  useLauncher: () => ({ userSettings: mockSettings }),
}));

import { AnimationProvider, useAnimation, DISABLED_ANIMATIONS_CSS, LOW_POWER_CLASS } from '../AnimationContext';

function Probe() {
  const { animationsEnabled } = useAnimation();
  return <span data-testid="probe">{animationsEnabled ? 'on' : 'off'}</span>;
}

function renderWith(settings: Partial<UserSettings>) {
  mockSettings = settings;
  return render(
    <AnimationProvider>
      <Probe />
    </AnimationProvider>,
  );
}

const injectedStyle = () => document.getElementById('disable-animations');

describe('AnimationProvider', () => {
  beforeEach(() => {
    vi.stubGlobal('matchMedia', vi.fn(() => ({ matches: false, addEventListener: vi.fn(), removeEventListener: vi.fn() })));
  });

  afterEach(() => {
    vi.unstubAllGlobals();
    document.documentElement.classList.remove(LOW_POWER_CLASS);
  });

  it('the disabled-animations CSS stops infinite animations', () => {
    expect(DISABLED_ANIMATIONS_CSS).toContain('animation-iteration-count: 1 !important');
  });

  it('injects nothing while animations are enabled (default)', () => {
    const { getByTestId, unmount } = renderWith({});
    expect(getByTestId('probe').textContent).toBe('on');
    expect(injectedStyle()).toBeNull();
    expect(document.documentElement.classList.contains(LOW_POWER_CLASS)).toBe(false);
    unmount();
  });

  it('injects the CSS with iteration-count when animations are disabled, and removes it on unmount', () => {
    const { getByTestId, unmount } = renderWith({ enableAnimations: false });
    expect(getByTestId('probe').textContent).toBe('off');
    expect(injectedStyle()?.textContent).toContain('animation-iteration-count: 1 !important');
    // Low power stays off: animations alone do not remove blur
    expect(document.documentElement.classList.contains(LOW_POWER_CLASS)).toBe(false);
    unmount();
    expect(injectedStyle()).toBeNull();
  });

  it('low power mode forces animations off and adds the low-power class', () => {
    const { getByTestId, unmount } = renderWith({ enableAnimations: true, lowPowerMode: true });
    expect(getByTestId('probe').textContent).toBe('off');
    expect(injectedStyle()).not.toBeNull();
    expect(document.documentElement.classList.contains(LOW_POWER_CLASS)).toBe(true);
    unmount();
    expect(document.documentElement.classList.contains(LOW_POWER_CLASS)).toBe(false);
    expect(injectedStyle()).toBeNull();
  });

  it('the OS "reduce motion" preference turns JS animations off (L-08)', () => {
    vi.stubGlobal('matchMedia', vi.fn(() => ({ matches: true, addEventListener: vi.fn(), removeEventListener: vi.fn() })));
    const { getByTestId, unmount } = renderWith({ enableAnimations: true });
    expect(getByTestId('probe').textContent).toBe('off');
    expect(injectedStyle()).not.toBeNull();
    unmount();
  });

  it('turning low power mode off restores animations', () => {
    const view = renderWith({ lowPowerMode: true });
    expect(view.getByTestId('probe').textContent).toBe('off');
    mockSettings = { lowPowerMode: false };
    view.rerender(
      <AnimationProvider>
        <Probe />
      </AnimationProvider>,
    );
    expect(view.getByTestId('probe').textContent).toBe('on');
    expect(document.documentElement.classList.contains(LOW_POWER_CLASS)).toBe(false);
    expect(injectedStyle()).toBeNull();
    view.unmount();
  });
});

describe('low power mode i18n', () => {
  it('has the new keys in en and es', () => {
    expect(en.settings.lowPowerMode).toBe('Low power mode');
    expect(es.settings.lowPowerMode).toBe('Modo bajo consumo');
    expect(en.settings.lowPowerModeDesc).toContain(en.settings.tray.hideOnLaunch);
    expect(es.settings.lowPowerModeDesc).toContain(es.settings.tray.hideOnLaunch);
  });
});
