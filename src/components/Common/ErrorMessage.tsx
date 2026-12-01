import { useState } from 'react';
import { AlertCircle, RotateCcw } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { Button } from './Button';

export interface ErrorMessageProps {
  /** What happened, in the player's words */
  title: string;
  /** What they can do about it */
  message?: string;
  /** Original technical text, hidden behind "Show details", selectable */
  details?: string;
  onRetry?: () => void;
  variant?: 'inline' | 'panel';
}

// docs/design/diseno-visual.md §3.4
export function ErrorMessage({ title, message, details, onRetry, variant = 'inline' }: ErrorMessageProps) {
  const { t } = useTranslation();
  const [showDetails, setShowDetails] = useState(false);
  const isPanel = variant === 'panel';

  return (
    <div
      role="alert"
      className={[
        'rounded-lg border border-danger-solid/30 bg-danger-solid/10',
        isPanel ? 'mx-auto flex max-w-md flex-col items-center p-6 text-center' : 'flex gap-3 p-3',
      ].join(' ')}
    >
      <AlertCircle className={`shrink-0 text-danger ${isPanel ? 'mb-3 h-8 w-8' : 'mt-0.5 h-5 w-5'}`} aria-hidden="true" />
      <div className="min-w-0 flex-1 space-y-2">
        <p className="font-medium text-danger">{title}</p>
        {message && <p className="text-sm text-fg-secondary">{message}</p>}
        {details && (
          <div>
            <button
              type="button"
              onClick={() => setShowDetails((v) => !v)}
              aria-expanded={showDetails}
              className="text-xs text-fg-muted underline hover:text-fg-secondary"
            >
              {showDetails ? t('common.hideDetails') : t('common.showDetails')}
            </button>
            {showDetails && (
              <pre className="mt-2 max-h-40 select-text overflow-auto whitespace-pre-wrap break-words rounded bg-app/60 p-2 text-left text-xs text-fg-secondary">
                {details}
              </pre>
            )}
          </div>
        )}
        {onRetry && (
          <div className={isPanel ? 'pt-2' : ''}>
            <Button type="button" variant="secondary" size="sm" icon={RotateCcw} onClick={onRetry}>
              {t('common.retry')}
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}

export default ErrorMessage;
