import React from 'react';
import { Dialog, DialogBackdrop, DialogPanel, DialogTitle } from '@headlessui/react';
import { X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { IconButton } from './IconButton';
import { useAnimationsEnabled } from '../../contexts/animationContextBase';

export type ModalDismiss = 'any' | 'explicit' | 'none';

export interface ModalProps {
  open: boolean;
  onClose: () => void;
  /**
   * any: Esc, X and click outside close it. explicit: Esc and X only.
   * none: nothing closes it (progress, required steps) and there is no X.
   */
  dismiss: ModalDismiss;
  /** Visible title and accessible name */
  title: string;
  size?: 'sm' | 'md' | 'lg' | 'full';
  initialFocus?: React.RefObject<HTMLElement | null>;
  footer?: React.ReactNode;
  children?: React.ReactNode;
}

const SIZES = {
  sm: 'max-w-sm',
  md: 'max-w-lg',
  lg: 'max-w-2xl',
  full: 'max-w-none w-[calc(100vw-2rem)] h-[calc(100vh-2rem)]',
};

/** Class on the Toaster container: clicking a toast must not count as "click outside" */
export const TOASTER_CLASS = 'lk-toaster';

const noop = () => {};

// docs/design/diseno-visual.md §3.3
export function Modal({ open, onClose, dismiss, title, size = 'md', initialFocus, footer, children }: ModalProps) {
  const { t } = useTranslation();
  const animationsEnabled = useAnimationsEnabled();
  const lastPointerOnToast = React.useRef(false);

  React.useEffect(() => {
    if (!open || dismiss !== 'any') return;
    const onPointerDown = (e: PointerEvent) => {
      lastPointerOnToast.current = e.target instanceof Element && e.target.closest(`.${TOASTER_CLASS}`) !== null;
    };
    document.addEventListener('pointerdown', onPointerDown, true);
    return () => document.removeEventListener('pointerdown', onPointerDown, true);
  }, [open, dismiss]);

  // Headless UI calls the same onClose for Esc and for click outside, without saying which,
  // so `explicit` and `none` give it a no-op and handle Esc themselves.
  const handleDialogClose = dismiss === 'any'
    ? () => {
      if (lastPointerOnToast.current) {
        lastPointerOnToast.current = false;
        return;
      }
      onClose();
    }
    : noop;

  const handleKeyDown = (e: React.KeyboardEvent) => {
    if (dismiss === 'explicit' && e.key === 'Escape') {
      e.stopPropagation();
      onClose();
    }
  };

  const fade = animationsEnabled
    ? 'transition duration-150 ease-out data-[closed]:opacity-0 motion-reduce:transition-none'
    : '';

  return (
    <Dialog
      open={open}
      onClose={handleDialogClose}
      initialFocus={initialFocus as React.MutableRefObject<HTMLElement | null> | undefined}
      className="relative z-modal"
    >
      <DialogBackdrop transition={animationsEnabled} className={`fixed inset-0 bg-black/60 backdrop-blur-sm ${fade}`} />
      <div className="fixed inset-0 flex items-center justify-center p-4">
        <DialogPanel
          transition={animationsEnabled}
          onKeyDown={handleKeyDown}
          className={`flex w-full ${SIZES[size]} max-h-[85vh] flex-col rounded-xl border border-line bg-surface shadow-2xl ${fade}`}
        >
          <div className="flex items-start justify-between gap-4 px-6 pt-5 pb-3">
            <DialogTitle className="text-lg font-semibold text-fg">{title}</DialogTitle>
            {dismiss !== 'none' && (
              <IconButton label={t('common.close')} icon={X} size="sm" onClick={onClose} className="-mr-2 -mt-1" />
            )}
          </div>
          <div className="min-h-0 flex-1 overflow-y-auto px-6 pb-5 text-fg-secondary">{children}</div>
          {footer && (
            <div className="flex justify-end gap-3 border-t border-line px-6 py-4">{footer}</div>
          )}
        </DialogPanel>
      </div>
    </Dialog>
  );
}

export default Modal;
