import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { Check, ExternalLink, Loader2, Share2 } from 'lucide-react';
import toast from 'react-hot-toast';
import { formatHiddenList, type RedactionCounts } from '../../utils/redactionSummary';
import { openExternal } from '../../utils/openExternal';

interface ShareLogButtonProps {
  /** Shares this instance's latest.log */
  modpackId?: string;
  /** Shares the launcher's own log instead (Settings → Support) */
  launcherLog?: 'current' | 'previous';
  className?: string;
}

/** Which Rust commands back the button. Both redact in Rust before anything leaves. */
export function shareLogCommands({ modpackId, launcherLog }: Pick<ShareLogButtonProps, 'modpackId' | 'launcherLog'>) {
  if (launcherLog) {
    const args = { previous: launcherLog === 'previous' };
    return { preview: 'preview_launcher_log', share: 'share_launcher_log', args, noLogKey: 'settings.supportLogs.noLog' };
  }
  return { preview: 'preview_shared_log', share: 'share_instance_log', args: { modpackId }, noLogKey: 'shareLog.noLog' };
}

/** Response of the `preview_shared_log` command */
interface SharePreview {
  counts: RedactionCounts;
  previewLines: string[];
  truncated: boolean;
}

type Step = 'idle' | 'checking' | 'confirm' | 'uploading' | 'done';

/**
 * Uploads the instance's latest.log to mclo.gs (public) after the player confirms,
 * then copies the link so they can paste it in the support channel.
 * Before confirming, the player sees what the launcher hides (tokens, IPs, emails, user paths)
 * and can look at the last lines exactly as they will be sent. Redaction happens in Rust.
 */
export function ShareLogButton({ modpackId, launcherLog, className = '' }: ShareLogButtonProps) {
  const { t, i18n } = useTranslation();
  const commands = shareLogCommands({ modpackId, launcherLog });
  const [step, setStep] = useState<Step>('idle');
  const [url, setUrl] = useState<string | null>(null);
  const [preview, setPreview] = useState<SharePreview | null>(null);
  const [showPreview, setShowPreview] = useState(false);

  const openConfirm = async () => {
    setStep('checking');
    setShowPreview(false);
    try {
      setPreview(await invoke<SharePreview>(commands.preview, commands.args));
      setStep('confirm');
    } catch (err) {
      if (String(err).includes('LOG_NOT_FOUND')) {
        setStep('idle');
        toast.error(t(commands.noLogKey));
        return;
      }
      // Without a preview the upload still goes through the same redaction in Rust
      setPreview(null);
      setStep('confirm');
    }
  };

  const upload = async () => {
    setStep('uploading');
    try {
      const link = await invoke<string>(commands.share, commands.args);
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
      toast.error(String(err).includes('LOG_NOT_FOUND') ? t(commands.noLogKey) : t('shareLog.failed'));
    }
  };

  if (step === 'done' && url) {
    return (
      <div className={`flex items-center gap-2 text-sm ${className}`}>
        <Check className="w-4 h-4 text-green-400 shrink-0" />
        <span className="text-dark-300">{t('shareLog.linkReady')}</span>
        <button
          type="button"
          onClick={() => openExternal(url).catch(console.error)}
          className="inline-flex items-center gap-1 text-lumina-400 hover:text-lumina-300 truncate"
        >
          {url.replace(/^https:\/\//, '')}
          <ExternalLink className="w-3 h-3 shrink-0" />
        </button>
      </div>
    );
  }

  if (step === 'confirm') {
    const hiddenList = formatHiddenList(preview?.counts, t, i18n.language);
    return (
      <div className={`rounded-lg border border-dark-600 bg-dark-800 p-3 text-sm ${className}`}>
        <p className="text-dark-200">{t('shareLog.confirmTextRedacted')}</p>
        {preview && (
          <p className="text-dark-300 mt-2" data-testid="share-log-summary">
            {hiddenList ? t('shareLog.hiddenSummary', { list: hiddenList }) : t('shareLog.nothingHidden')}
          </p>
        )}
        {preview?.truncated && <p className="text-dark-400 mt-1">{t('shareLog.truncated')}</p>}
        {preview && preview.previewLines.length > 0 && (
          <div className="mt-2">
            <button
              type="button"
              onClick={() => setShowPreview((v) => !v)}
              className="text-lumina-400 hover:text-lumina-300"
            >
              {showPreview ? t('shareLog.hidePreview') : t('shareLog.preview')}
            </button>
            {showPreview && (
              <div className="mt-2">
                <p className="text-dark-400 text-xs mb-1">{t('shareLog.previewTitle')}</p>
                <pre className="max-h-60 overflow-auto rounded bg-dark-900 p-2 text-xs text-dark-200 whitespace-pre-wrap break-all select-text">
                  {preview.previewLines.join('\n')}
                </pre>
              </div>
            )}
          </div>
        )}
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

  const busy = step === 'uploading' || step === 'checking';
  return (
    <button
      type="button"
      onClick={openConfirm}
      disabled={busy}
      className={`inline-flex items-center gap-1.5 px-3 py-1.5 bg-dark-700 hover:bg-dark-600 text-dark-200 text-sm rounded-lg transition-colors disabled:opacity-60 ${className}`}
      title={t('shareLog.tooltip')}
    >
      {busy ? <Loader2 className="w-4 h-4 animate-spin" /> : <Share2 className="w-4 h-4" />}
      <span>
        {step === 'uploading' ? t('shareLog.uploading') : step === 'checking' ? t('shareLog.checking') : t('shareLog.button')}
      </span>
    </button>
  );
}

export default ShareLogButton;
