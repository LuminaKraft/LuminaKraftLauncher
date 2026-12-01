import { ShieldAlert, Wrench } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import { translateIntegrityIssue } from '../../utils/backendMessages';
import { Modal } from '../Common/Modal';
import { Button } from '../Common/Button';

interface IntegrityErrorModalProps {
    isOpen: boolean;
    onClose: () => void;
    onRepair: () => void;
    issues: string[];
    modpackName?: string;
    title?: string; // Optional custom title
}

export function IntegrityErrorModal({
    isOpen,
    onClose,
    onRepair,
    issues,
    modpackName,
    title
}: IntegrityErrorModalProps) {
    const { t } = useTranslation();

    return (
        <Modal
            open={isOpen}
            onClose={onClose}
            dismiss="explicit"
            title={title || t('integrity.title', 'Verificación Fallida')}
            size="sm"
            footer={
                <>
                    <Button type="button" variant="secondary" onClick={onClose}>
                        {t('common.cancel', 'Cancelar')}
                    </Button>
                    <Button
                        type="button"
                        icon={Wrench}
                        onClick={() => {
                            onRepair();
                            onClose();
                        }}
                    >
                        {t('integrity.repairAction', 'Reparar')}
                    </Button>
                </>
            }
        >
            <div className="flex flex-col items-center text-center">
                {/* Icon */}
                <div className="w-16 h-16 rounded-full bg-danger-solid/10 flex items-center justify-center mb-4 border border-danger-solid/30">
                    <ShieldAlert size={32} className="text-danger" strokeWidth={1.5} aria-hidden="true" />
                </div>

                {/* Subtitle */}
                <p className="text-fg-secondary text-sm mb-5 max-w-xs mx-auto leading-relaxed">
                    {modpackName
                        ? t('integrity.subtitleWithModpack', { modpack: modpackName, defaultValue: `Se han detectado problemas de integridad en "${modpackName}".` })
                        : t('integrity.subtitle', 'Los archivos locales no coinciden con la versión del servidor.')}
                </p>

                {/* Issues List or Single Message */}
                <div className="w-full bg-app/60 rounded-lg border border-line p-4 text-left">
                    <ul className="space-y-2 max-h-48 overflow-y-auto custom-scrollbar px-1">
                        {issues.map((issue, index) => (
                            <li key={index} className="text-sm text-danger flex items-start gap-2.5">
                                <span className="mt-1.5 w-1 h-1 rounded-full bg-danger-solid flex-shrink-0" aria-hidden="true" />
                                <span className="leading-snug break-words">{translateIntegrityIssue(issue, t)}</span>
                            </li>
                        ))}
                    </ul>
                </div>
            </div>
        </Modal>
    );
}
