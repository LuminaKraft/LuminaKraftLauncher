import { useTranslation } from 'react-i18next';
import { AlertTriangle, Wrench, FolderOpen, ExternalLink, RotateCcw } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import type { KnownError } from '../utils/knownErrors';
import LauncherService from '../services/launcherService';
import { ShareLogButton } from './Common/ShareLogButton';
import { Modal } from './Common/Modal';
import { Button } from './Common/Button';

interface KnownErrorModalProps {
    isOpen: boolean;
    onClose: () => void;
    onRepair?: () => void;
    knownError: KnownError;
    modpackId?: string;
    originalError?: string;
    /** One extra fix button for this error (e.g. turn the Java profile off). Closes the dialog. */
    extraAction?: { label: string; onClick: () => void };
}

export function KnownErrorModal({
    isOpen,
    onClose,
    onRepair,
    knownError,
    modpackId,
    originalError,
    extraAction,
}: KnownErrorModalProps) {
    const { t, i18n } = useTranslation();

    // Don't render if no knownError
    if (!knownError) return null;

    // Get localized content based on current language
    const lang = i18n.language?.startsWith('es') ? 'es' : 'en';
    const localized = knownError[lang] || knownError.en;

    const handleOpenLogsFolder = async () => {
        if (modpackId) {
            try {
                await LauncherService.getInstance().openInstanceFolder(modpackId);
            } catch (error) {
                console.error('Failed to open logs folder:', error);
            }
        }
    };

    return (
        <Modal
            open={isOpen}
            onClose={onClose}
            dismiss="any"
            title={localized.title}
            footer={
                <>
                    {extraAction && (
                        <Button
                            type="button"
                            icon={RotateCcw}
                            onClick={() => {
                                extraAction.onClick();
                                onClose();
                            }}
                        >
                            {extraAction.label}
                        </Button>
                    )}
                    {knownError.canRetry && onRepair && (
                        <Button
                            type="button"
                            icon={Wrench}
                            onClick={() => {
                                onRepair();
                                onClose();
                            }}
                        >
                            {t('knownErrors.retryButton')}
                        </Button>
                    )}
                    {modpackId && (
                        <Button type="button" variant="secondary" icon={FolderOpen} onClick={handleOpenLogsFolder}>
                            {t('knownErrors.openFolder')}
                        </Button>
                    )}
                    <Button type="button" variant="secondary" onClick={onClose}>
                        {t('app.close')}
                    </Button>
                </>
            }
        >
            <div className="space-y-4">
                {/* Solution */}
                <div className="rounded-lg border border-warning/30 bg-warning/10 p-4">
                    <h3 className="mb-2 flex items-center gap-2 text-sm font-medium text-warning">
                        <AlertTriangle className="h-4 w-4 shrink-0" aria-hidden="true" />
                        {t('knownErrors.solution')}
                    </h3>
                    <p className="text-sm text-fg-secondary whitespace-pre-line">
                        {localized.solution}
                    </p>
                </div>

                {/* Original Error (collapsed by default) */}
                {originalError && (
                    <details className="group">
                        <summary className="text-xs text-fg-muted cursor-pointer hover:text-fg-secondary transition-colors">
                            {t('knownErrors.showTechnicalDetails')}
                        </summary>
                        <div className="mt-2 p-3 bg-app rounded-lg text-xs text-fg-secondary font-mono overflow-x-auto select-text">
                            {originalError}
                        </div>
                    </details>
                )}

                {/* Discord Support */}
                <div className="flex items-center gap-2 text-sm text-fg-muted">
                    <span>{t('knownErrors.needHelp')}</span>
                    <button
                        type="button"
                        onClick={() => invoke('open_url', { url: 'https://discord.gg/5wwpdpu83K' }).catch(console.error)}
                        className="inline-flex items-center gap-1 text-accent hover:underline"
                    >
                        {t('knownErrors.openTicket')}
                        <ExternalLink className="w-3 h-3" aria-hidden="true" />
                    </button>
                </div>

                {/* Share latest.log so support can read it from a link */}
                {modpackId && <ShareLogButton modpackId={modpackId} />}
            </div>
        </Modal>
    );
}

export default KnownErrorModal;
