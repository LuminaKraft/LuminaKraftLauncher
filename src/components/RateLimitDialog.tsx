import { useTranslation } from 'react-i18next';
import { X, LogIn, Link } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import { Modal } from './Common/Modal';
import { Button } from './Common/Button';

interface RateLimitDialogProps {
  isOpen: boolean;
  onClose: () => void;
  errorCode: string;
  limit: number;
  resetAt: string;
  onLogin?: () => void;
  onJoinDiscord?: () => void;
}

const DISCORD_INVITE_URL = 'https://discord.gg/5wwpdpu83K'; // same invite as the rest of the launcher

export default function RateLimitDialog({
  isOpen,
  onClose,
  errorCode,
  limit,
  resetAt,
  onLogin,
  onJoinDiscord
}: RateLimitDialogProps) {
  const { t } = useTranslation();

  const openDiscordInvite = () => {
    invoke('open_url', { url: DISCORD_INVITE_URL }).catch(console.error);
    onJoinDiscord?.();
  };

  const getContent = () => {
    switch (errorCode) {
      case 'LIMIT_EXCEEDED_ANON':
        return {
          title: t('rateLimit.exceeded'),
          description: t('rateLimit.linkDiscordAuthDesc'),
          buttonText: t('auth.signIn'),
          buttonIcon: LogIn,
          action: onLogin
        };
      case 'LIMIT_EXCEEDED_AUTH':
        return {
          title: t('rateLimit.exceeded'),
          description: t('rateLimit.joinDiscordDesc'),
          buttonText: t('rateLimit.joinDiscord'),
          buttonIcon: Link,
          action: openDiscordInvite
        };
      default:
        return {
          title: t('rateLimit.exceeded'),
          description: t('rateLimit.limitReached', { limit }),
          buttonText: t('common.close'),
          buttonIcon: X,
          action: onClose
        };
    }
  };

  const content = getContent();
  const Icon = content.buttonIcon;

  return (
    <Modal
      open={isOpen}
      onClose={onClose}
      dismiss="any"
      title={content.title}
      footer={
        <>
          <Button type="button" variant="secondary" onClick={onClose}>
            {t('common.close')}
          </Button>
          {content.action !== onClose && (
            <Button
              type="button"
              icon={Icon}
              onClick={() => {
                content.action?.();
                onClose();
              }}
            >
              {content.buttonText}
            </Button>
          )}
        </>
      }
    >
      <p className="text-sm text-fg-secondary mb-4">
        {content.description}
      </p>

      {(errorCode === 'LIMIT_EXCEEDED_ANON' || errorCode === 'LIMIT_EXCEEDED_AUTH') && (
        <div className="bg-surface-raised rounded-lg p-3 border border-line mb-4">
          <div className="flex items-center justify-between text-sm mb-2">
            <span className="text-fg-secondary">{t('rateLimit.currentLimit')}</span>
            <span className="text-fg font-medium">{limit}/h</span>
          </div>

          {errorCode === 'LIMIT_EXCEEDED_ANON' && (
            <div className="flex items-center justify-between text-sm mb-2">
              <span className="text-accent font-medium">{t('auth.signIn')}</span>
              <span className="text-accent font-bold">10/h</span>
            </div>
          )}

          <div className="flex items-center justify-between text-sm">
            <span className="text-indigo-300 font-medium">Discord</span>
            <span className="text-indigo-300 font-bold">50/h</span>
          </div>
        </div>
      )}

      <p className="text-xs text-fg-muted">
        {t('rateLimit.resetIn')} {new Date(resetAt).toLocaleTimeString([], { hour: '2-digit', minute: '2-digit' })}
      </p>
    </Modal>
  );
}
