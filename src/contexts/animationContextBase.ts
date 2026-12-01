import React, { createContext, useContext } from 'react';

// Kept apart from AnimationContext.tsx so shared components (Button, Modal…) can read the
// animations setting without importing LauncherContext and everything it pulls in.

export interface AnimationContextType {
  animationsEnabled: boolean;
  getAnimationClass: (_baseClass: string, _animatedClass?: string) => string;
  getAnimationStyle: (_style: React.CSSProperties) => React.CSSProperties;
  getDelay: (_delay: number) => number;
  withDelay: (_callback: () => void, _delay: number) => void;
}

export const AnimationContext = createContext<AnimationContextType | undefined>(undefined);

/** Whether animations are on; true outside the provider (tests, isolated components) */
export const useAnimationsEnabled = (): boolean =>
  useContext(AnimationContext)?.animationsEnabled ?? true;
