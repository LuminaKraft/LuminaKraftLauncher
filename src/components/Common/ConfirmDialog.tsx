import { useRef } from 'react';
import { AlertTriangle, Trash2 } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Modal } from './Modal';
import { Button } from './Button';

export interface ConfirmDialogProps {
  open: boolean;
  title: string;
  message: string;
  /** danger: red button and initial focus on Cancel. default: primary button */
  variant: 'danger' | 'default';
  /** The caller closes the dialog here if needed: it never closes itself */
  onConfirm: () => void;
  /** Called by Cancel, Esc and the X. The caller closes the dialog here */
  onCancel: () => void;
  confirmLabel?: string;
  cancelLabel?: string;
  /** Spinner on Confirm; the dialog can't be dismissed meanwhile */
  loading?: boolean;
}

// docs/design/diseno-visual.md §3.5
export function ConfirmDialog({
  open, title, message, variant, onConfirm, onCancel, confirmLabel, cancelLabel, loading = false,
}: ConfirmDialogProps) {
  const { t } = useTranslation();
  const cancelRef = useRef<HTMLButtonElement>(null);
  const Icon = variant === 'danger' ? Trash2 : AlertTriangle;

  return (
    <Modal
      open={open}
      onClose={loading ? () => {} : onCancel}
      dismiss={loading ? 'none' : 'explicit'}
      title={title}
      size="sm"
      initialFocus={variant === 'danger' ? cancelRef : undefined}
      footer={
        <>
          <Button ref={cancelRef} type="button" variant="secondary" onClick={onCancel} disabled={loading}>
            {cancelLabel ?? t('common.cancel')}
          </Button>
          <Button type="button" variant={variant === 'danger' ? 'danger' : 'primary'} onClick={onConfirm} loading={loading}>
            {confirmLabel ?? t('common.confirm')}
          </Button>
        </>
      }
    >
      <div className="flex items-start gap-3">
        <Icon
          className={`mt-0.5 h-5 w-5 shrink-0 ${variant === 'danger' ? 'text-danger' : 'text-warning'}`}
          aria-hidden="true"
        />
        <p className="whitespace-pre-line leading-relaxed">{message}</p>
      </div>
    </Modal>
  );
}

interface LegacyConfirmDialogProps {
  isOpen: boolean;
  onClose: () => void;
  onConfirm: () => void;
  onCancel?: () => void;
  title: string;
  message: string;
  confirmText?: string;
  cancelText?: string;
  variant?: 'danger' | 'warning' | 'info';
}

/**
 * Old API, kept for the places whose Cancel button does something different from Esc/X
 * (MyModpacksPage, and the publish/edit forms until version 2 migrates them).
 * Cancel runs onCancel then onClose, Confirm runs onConfirm then onClose, Esc and X only onClose.
 */
export function LegacyConfirmDialog({
  isOpen, onClose, onConfirm, onCancel, title, message, confirmText, cancelText, variant = 'warning',
}: LegacyConfirmDialogProps) {
  const { t } = useTranslation();
  const isDanger = variant === 'danger';

  return (
    <Modal
      open={isOpen}
      onClose={onClose}
      dismiss="explicit"
      title={title}
      size="sm"
      footer={
        <>
          <Button type="button" variant="secondary" onClick={() => { onCancel?.(); onClose(); }}>
            {cancelText ?? t('common.cancel')}
          </Button>
          <Button type="button" variant={isDanger ? 'danger' : 'primary'} onClick={() => { onConfirm(); onClose(); }}>
            {confirmText ?? t('common.confirm')}
          </Button>
        </>
      }
    >
      <div className="flex items-start gap-3">
        <AlertTriangle className={`mt-0.5 h-5 w-5 shrink-0 ${isDanger ? 'text-danger' : 'text-warning'}`} aria-hidden="true" />
        <p className="whitespace-pre-line leading-relaxed">{message}</p>
      </div>
    </Modal>
  );
}

export default ConfirmDialog;

export type { LegacyConfirmDialogProps };
