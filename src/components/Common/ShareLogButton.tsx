import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { Check, ExternalLink, Loader2, Share2 } from 'lucide-react';
import toast from 'react-hot-toast';

interface ShareLogButtonProps {
  modpackId: string;
  className?: string;
}

type Step = 'idle' | 'confirm' | 'uploading' | 'done';

/**
 * Uploads the instance's latest.log to mclo.gs (public) after the player confirms,
 * then copies the link so they can paste it in the support channel.
 */
export function ShareLogButton({ modpackId, className = '' }: ShareLogButtonProps) {
  const { t } = useTranslation();
  const [step, setStep] = useState<Step>('idle');
  const [url, setUrl] = useState<string | null>(null);

  const upload = async () => {
    setStep('uploading');
    try {
      const link = await invoke<string>('share_instance_log', { modpackId });
      setUrl(link);
      setStep('done');
      try {
        await navigator.clipboard.writeText(link);
        toast.success(t('shareLog.copied'));
      } catch {
        // Clipboard can be blocked: the link is still shown to copy by hand
      }
    } catch (err) {
      setStep('idle');
      toast.error(String(err).includes('LOG_NOT_FOUND') ? t('shareLog.noLog') : t('shareLog.failed'));
    }
  };

  if (step === 'done' && url) {
    return (
      <div className={`flex items-center gap-2 text-sm ${className}`}>
        <Check className="w-4 h-4 text-green-400 shrink-0" />
        <span className="text-dark-300">{t('shareLog.linkReady')}</span>
        <button
          type="button"
          onClick={() => invoke('open_url', { url }).catch(console.error)}
          className="inline-flex items-center gap-1 text-lumina-400 hover:text-lumina-300 truncate"
        >
          {url.replace(/^https:\/\//, '')}
          <ExternalLink className="w-3 h-3 shrink-0" />
        </button>
      </div>
    );
  }

  if (step === 'confirm') {
    return (
      <div className={`rounded-lg border border-dark-600 bg-dark-800 p-3 text-sm ${className}`}>
        <p className="text-dark-200">{t('shareLog.confirmText')}</p>
        <div className="flex gap-2 mt-3">
          <button
            type="button"
            onClick={upload}
            className="px-3 py-1.5 bg-lumina-600 hover:bg-lumina-700 text-white rounded-lg"
          >
            {t('shareLog.confirmButton')}
          </button>
          <button
            type="button"
            onClick={() => setStep('idle')}
            className="px-3 py-1.5 bg-dark-700 hover:bg-dark-600 text-dark-200 rounded-lg"
          >
            {t('app.cancel')}
          </button>
        </div>
      </div>
    );
  }

  return (
    <button
      type="button"
      onClick={() => setStep('confirm')}
      disabled={step === 'uploading'}
      className={`inline-flex items-center gap-1.5 px-3 py-1.5 bg-dark-700 hover:bg-dark-600 text-dark-200 text-sm rounded-lg transition-colors disabled:opacity-60 ${className}`}
      title={t('shareLog.tooltip')}
    >
      {step === 'uploading' ? <Loader2 className="w-4 h-4 animate-spin" /> : <Share2 className="w-4 h-4" />}
      <span>{step === 'uploading' ? t('shareLog.uploading') : t('shareLog.button')}</span>
    </button>
  );
}

export default ShareLogButton;
