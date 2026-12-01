import React, { useState, useEffect } from 'react';
import { Loader2, X } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Modal } from './Modal';
import { Button } from './Button';

interface LoadingModalProps {
  isOpen: boolean;
  message?: string;
  submessage?: string;
  onCancel?: () => void;
  cancelDelay?: number; // ms before showing cancel button
}

export const LoadingModal: React.FC<LoadingModalProps> = ({
  isOpen,
  message,
  submessage,
  onCancel,
  cancelDelay = 3000
}) => {
  const { t } = useTranslation();
  const [showCancel, setShowCancel] = useState(false);

  useEffect(() => {
    if (!isOpen) {
      setShowCancel(false);
      return;
    }

    if (!onCancel) return;

    const timer = setTimeout(() => {
      setShowCancel(true);
    }, cancelDelay);

    return () => clearTimeout(timer);
  }, [isOpen, onCancel, cancelDelay]);

  return (
    <Modal open={isOpen} onClose={() => {}} dismiss="none" title={message ?? t('common.loading')} size="sm">
      <div className="flex flex-col items-center space-y-4 pt-2">
        {/* Spinner */}
        <div className="relative">
          <Loader2 className="w-12 h-12 text-accent animate-spin" aria-hidden="true" />
          {/* Glow effect */}
          <div className="absolute inset-0 blur-xl bg-lumina-400/30 animate-pulse" aria-hidden="true"></div>
        </div>

        {submessage && (
          <p className="text-sm text-fg-secondary text-center">
            {submessage}
          </p>
        )}

        {/* Progress indicator */}
        <div className="w-full bg-surface-raised rounded-full h-1.5 overflow-hidden" aria-hidden="true">
          <div className="h-full bg-gradient-to-r from-lumina-500 to-lumina-300 animate-loading-bar"></div>
        </div>

        {/* Cancel button - appears after delay */}
        {showCancel && onCancel && (
          <Button type="button" variant="ghost" size="sm" icon={X} onClick={onCancel}>
            {t('common.cancel')}
          </Button>
        )}
      </div>
    </Modal>
  );
};
