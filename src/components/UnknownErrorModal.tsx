import { useTranslation } from 'react-i18next';
import { AlertTriangle, FolderOpen, ExternalLink } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import LauncherService from '../services/launcherService';
import { Modal } from './Common/Modal';
import { Button } from './Common/Button';

interface UnknownErrorModalProps {
    isOpen: boolean;
    onClose: () => void;
    modpackId?: string;
    errorMessage: string;
}

export function UnknownErrorModal({
    isOpen,
    onClose,
    modpackId,
    errorMessage,
}: UnknownErrorModalProps) {
    const { t } = useTranslation();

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
            title={t('errors.errorOccurred')}
            footer={
                <>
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
                {/* Error Message */}
                <div className="flex gap-3 rounded-lg border border-danger-solid/30 bg-danger-solid/10 p-4">
                    <AlertTriangle className="mt-0.5 h-5 w-5 shrink-0 text-danger" aria-hidden="true" />
                    <p className="text-sm text-fg-secondary whitespace-pre-line select-text">
                        {errorMessage}
                    </p>
                </div>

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
            </div>
        </Modal>
    );
}

export default UnknownErrorModal;
