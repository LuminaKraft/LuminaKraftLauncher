import { useState } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { Check, Copy } from 'lucide-react';
import toast from 'react-hot-toast';
import { ShareLogButton } from '../Common/ShareLogButton';
import { formatHiddenList, type RedactionCounts } from '../../utils/redactionSummary';

type Session = 'current' | 'previous';

/**
 * Settings → Support: share or copy launcher.log / launcher.old.log for support.
 * Both go through the same redaction in Rust as the game log; if redaction fails,
 * nothing is copied (never the raw text).
 */
export function SupportLogs() {
  const { t, i18n } = useTranslation();
  const [session, setSession] = useState<Session>('current');
  const [copied, setCopied] = useState(false);

  const handleCopy = async () => {
    try {
      const redacted = await invoke<{ text: string; counts: RedactionCounts }>('copy_launcher_log', {
        previous: session === 'previous',
      });
      await navigator.clipboard.writeText(redacted.text);
      setCopied(true);
      const hiddenList = formatHiddenList(redacted.counts, t, i18n.language);
      toast.success(
        hiddenList
          ? t('settings.supportLogs.copiedHidden', { list: hiddenList })
          : t('settings.supportLogs.copied'),
      );
      setTimeout(() => setCopied(false), 2000);
    } catch (err) {
      toast.error(
        String(err).includes('LOG_NOT_FOUND') ? t('settings.supportLogs.noLog') : t('settings.supportLogs.copyFailed'),
      );
    }
  };

  return (
    <div className="space-y-3">
      <div className="flex flex-wrap items-center gap-2">
        <select
          aria-label={t('settings.supportLogs.whichLog')}
          value={session}
          onChange={(e) => setSession(e.target.value as Session)}
          className="bg-dark-700 border border-dark-600 text-dark-200 text-sm rounded-lg px-2 py-1.5"
        >
          <option value="current">{t('settings.supportLogs.currentSession')}</option>
          <option value="previous">{t('settings.supportLogs.previousSession')}</option>
        </select>
        {/* key: a new session resets the share flow (preview, link) */}
        <ShareLogButton key={session} launcherLog={session} />
        <button
          type="button"
          onClick={handleCopy}
          className="inline-flex items-center gap-1.5 px-3 py-1.5 bg-dark-700 hover:bg-dark-600 text-dark-200 text-sm rounded-lg transition-colors"
        >
          {copied ? <Check className="w-4 h-4 text-green-400" /> : <Copy className="w-4 h-4" />}
          <span>{t('settings.supportLogs.copyRedacted')}</span>
        </button>
      </div>
    </div>
  );
}

export default SupportLogs;
