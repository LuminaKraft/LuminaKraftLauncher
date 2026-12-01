import React from 'react';
import type { LucideIcon } from 'lucide-react';
import { BUTTON_VARIANTS } from './Button';

export interface IconButtonProps extends Omit<React.ButtonHTMLAttributes<HTMLButtonElement>, 'type' | 'children'> {
  /** Accessible name; also shown as the tooltip */
  label: string;
  icon: LucideIcon;
  variant?: 'ghost' | 'secondary' | 'danger';
  size?: 'sm' | 'md';
  type?: 'button' | 'submit';
}

const SIZES = { sm: 'h-8 w-8', md: 'h-10 w-10' };
const ICON_SIZES = { sm: 'h-4 w-4', md: 'h-5 w-5' };

// docs/design/diseno-visual.md §3.2
export const IconButton = React.forwardRef<HTMLButtonElement, IconButtonProps>(function IconButton(
  { label, icon: Icon, variant = 'ghost', size = 'md', type = 'button', className = '', ...rest },
  ref,
) {
  return (
    <button
      ref={ref}
      type={type}
      aria-label={label}
      title={label}
      className={[
        'inline-flex items-center justify-center rounded-lg transition-colors',
        'disabled:opacity-50 disabled:cursor-not-allowed',
        BUTTON_VARIANTS[variant],
        SIZES[size],
        className,
      ].filter(Boolean).join(' ')}
      {...rest}
    >
      <Icon className={ICON_SIZES[size]} aria-hidden="true" />
    </button>
  );
});

export default IconButton;
