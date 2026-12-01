import React from 'react';
import { Loader2, type LucideIcon } from 'lucide-react';
import { useAnimationsEnabled } from '../../contexts/animationContextBase';

export type ButtonVariant = 'primary' | 'secondary' | 'danger' | 'ghost';
export type ButtonSize = 'sm' | 'md' | 'lg';

// docs/design/diseno-visual.md §3.1
export const BUTTON_VARIANTS: Record<ButtonVariant, string> = {
  primary: 'bg-primary text-fg enabled:hover:bg-primary-hover',
  secondary: 'bg-surface-raised text-fg border border-line-strong enabled:hover:bg-surface-hover',
  danger: 'bg-danger-solid text-fg enabled:hover:bg-danger-solid-hover',
  ghost: 'bg-transparent text-fg-secondary enabled:hover:bg-surface-raised enabled:hover:text-fg',
};

const SIZES: Record<ButtonSize, string> = {
  sm: 'h-8 px-3 text-xs gap-1.5',
  md: 'h-10 px-4 text-sm gap-2',
  // Main action of a full-screen step (setup wizard)
  lg: 'h-12 px-6 text-base gap-2',
};

export interface ButtonProps extends Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'type'> {
  /** Required so every button says whether it submits a form */
  type: 'button' | 'submit';
  variant?: ButtonVariant;
  size?: ButtonSize;
  /** Shows a spinner in place of the icon, disables the button and keeps its width */
  loading?: boolean;
  icon?: LucideIcon;
  fullWidth?: boolean;
}

export const Button = React.forwardRef<HTMLButtonElement, ButtonProps>(function Button(
  { type, variant = 'primary', size = 'md', loading = false, icon: Icon, fullWidth = false, disabled, className = '', children, ...rest },
  ref,
) {
  const animationsEnabled = useAnimationsEnabled();
  const isDisabled = disabled || loading;
  const iconClass = 'h-4 w-4 shrink-0';

  return (
    <button
      ref={ref}
      type={type}
      disabled={isDisabled}
      aria-busy={loading || undefined}
      className={[
        'inline-flex items-center justify-center rounded-lg font-medium transition-colors',
        'disabled:opacity-50 disabled:cursor-not-allowed',
        animationsEnabled ? 'motion-safe:enabled:active:scale-[0.98]' : '',
        BUTTON_VARIANTS[variant],
        SIZES[size],
        fullWidth ? 'w-full' : '',
        className,
      ].filter(Boolean).join(' ')}
      {...rest}
    >
      {loading ? (
        <Loader2 className={`${iconClass} animate-spin`} aria-hidden="true" />
      ) : (
        Icon && <Icon className={iconClass} aria-hidden="true" />
      )}
      {children}
    </button>
  );
});

export default Button;
