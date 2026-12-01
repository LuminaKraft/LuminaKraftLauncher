import React, { useContext, useCallback, useMemo, ReactNode } from 'react';
import { useLauncher } from './LauncherContext';
import { AnimationContext } from './animationContextBase';

export { useAnimationsEnabled } from './animationContextBase';

export const LOW_POWER_CLASS = 'low-power';

// Injected when animations are off. `iteration-count: 1` stops infinite ones
// (animate-spin/pulse/ping), which otherwise keep repeating at 0.01 ms.
export const DISABLED_ANIMATIONS_CSS = `
        *, *::before, *::after {
          animation-duration: 0.01ms !important;
          animation-delay: -0.01ms !important;
          animation-iteration-count: 1 !important;
          transition-duration: 0.01ms !important;
          transition-delay: 0.01ms !important;
        }
      `;

const REDUCED_MOTION_QUERY = '(prefers-reduced-motion: reduce)';

/** The OS "reduce motion" preference, kept up to date if the player changes it (L-08). */
function usePrefersReducedMotion(): boolean {
  const [reduced, setReduced] = React.useState(() =>
    typeof window !== 'undefined' && typeof window.matchMedia === 'function'
      ? window.matchMedia(REDUCED_MOTION_QUERY).matches
      : false,
  );
  React.useEffect(() => {
    if (typeof window.matchMedia !== 'function') return;
    const query = window.matchMedia(REDUCED_MOTION_QUERY);
    const onChange = (e: MediaQueryListEvent) => setReduced(e.matches);
    query.addEventListener?.('change', onChange);
    return () => query.removeEventListener?.('change', onChange);
  }, []);
  return reduced;
}

export function AnimationProvider({ children }: { children: ReactNode }) {
  const { userSettings } = useLauncher();
  const lowPowerMode = userSettings.lowPowerMode === true; // default to false
  const prefersReducedMotion = usePrefersReducedMotion();
  // Low power mode and the OS "reduce motion" preference force animations off
  // without touching the saved animations setting
  const animationsEnabled = userSettings.enableAnimations !== false && !lowPowerMode && !prefersReducedMotion; // default to true

  const getAnimationClass = useCallback((baseClass: string, animatedClass: string = '') => {
    if (!animationsEnabled) return baseClass;
    return `${baseClass} ${animatedClass}`.trim();
  }, [animationsEnabled]);

  const getAnimationStyle = useCallback((style: React.CSSProperties): React.CSSProperties => {
    if (!animationsEnabled) {
      // Completely disable all animations, transitions, and transforms
      const disabledStyle: React.CSSProperties = {
        ...style,
        transition: 'none !important' as any,
        animation: 'none !important' as any,
        animationDuration: '0s !important' as any,
        animationDelay: '0s !important' as any,
        transitionDuration: '0s !important' as any,
        transitionDelay: '0s !important' as any,
      };

      // Remove scale transforms but keep other transforms like translate
      if (style.transform) {
        disabledStyle.transform = style.transform
          .replace(/scale\([^)]+\)/g, '')
          .replace(/rotate\([^)]+\)/g, '')
          .trim();
      }

      return disabledStyle;
    }
    return style;
  }, [animationsEnabled]);

  // Get appropriate delay - returns 0 if animations are disabled, original delay if enabled
  const getDelay = useCallback((delay: number): number => {
    return animationsEnabled ? delay : 0;
  }, [animationsEnabled]);

  // Execute callback with appropriate delay
  const withDelay = useCallback((callback: () => void, delay: number): void => {
    const actualDelay = animationsEnabled ? delay : 0;
    setTimeout(callback, actualDelay);
  }, [animationsEnabled]);

  // Add global CSS to disable animations when setting is off
  React.useEffect(() => {
    if (!animationsEnabled) {
      const style = document.createElement('style');
      style.id = 'disable-animations';
      style.textContent = DISABLED_ANIMATIONS_CSS;
      document.head.appendChild(style);

      return () => {
        const existingStyle = document.getElementById('disable-animations');
        if (existingStyle) {
          existingStyle.remove();
        }
      };
    }
  }, [animationsEnabled]);

  // Low power mode: `low-power` class on <html> turns off blur effects (see App.css)
  React.useEffect(() => {
    if (!lowPowerMode) return;
    const root = document.documentElement;
    root.classList.add(LOW_POWER_CLASS);
    return () => {
      root.classList.remove(LOW_POWER_CLASS);
    };
  }, [lowPowerMode]);

  const contextValue = useMemo(() => ({
    animationsEnabled,
    getAnimationClass,
    getAnimationStyle,
    getDelay,
    withDelay,
  }), [animationsEnabled, getAnimationClass, getAnimationStyle, getDelay, withDelay]);

  return (
    <AnimationContext.Provider value={contextValue}>
      {children}
    </AnimationContext.Provider>
  );
}

export const useAnimation = () => {
  const context = useContext(AnimationContext);
  
  if (context === undefined) {
    throw new Error('useAnimation must be used within an AnimationProvider');
  }
  
  return context;
}; 