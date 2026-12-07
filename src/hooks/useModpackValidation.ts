import { useState, useRef } from 'react';
import toast from 'react-hot-toast';
import { useTranslation } from 'react-i18next';
import ModpackValidationService, { ModFileInfo } from '../services/modpackValidationService';
import ModpackManagementService from '../services/modpackManagementService';
import { ParsedModpackData } from '../types/launcher';

interface ValidationData {
    modpackName: string;
    modsWithoutUrl: ModFileInfo[];
    modsInOverrides: string[];
}

interface UseModpackValidationProps {
    onManifestParsed?: (_data: ParsedModpackData) => void;
}

export type ValidationStatus = 'idle' | 'pending' | 'valid' | 'invalid' | 'plain';

export function useModpackValidation({ onManifestParsed }: UseModpackValidationProps = {}) {
    const { t } = useTranslation();
    const [isParsing, setIsParsing] = useState(false);
    const [validationData, setValidationData] = useState<ValidationData | null>(null);
    const [showValidationDialog, setShowValidationDialog] = useState(false);
    const [manifestParsed, setManifestParsed] = useState(false);
    const [validationStatus, setValidationStatus] = useState<ValidationStatus>('idle');
    // Why the selected file was refused; stays until another one is selected
    const [validationError, setValidationError] = useState<string | null>(null);
    // Only the latest request may answer: an older file's result must not approve a newer one
    const latestRequest = useRef(0);

    const validationService = ModpackValidationService.getInstance();
    const service = ModpackManagementService.getInstance();

    const validateAndParseManifest = async (file: File) => {
        const request = ++latestRequest.current;
        const isStale = () => request !== latestRequest.current;
        setIsParsing(true);
        setManifestParsed(false);
        setValidationStatus('pending');
        setValidationError(null);
        const fail = (message: string) => {
            setValidationStatus('invalid');
            setValidationError(message);
            toast.error(message);
            return false;
        };
        const describe = (error: string) => {
            if (error.includes('INVALID_MODPACK')) return t('errors.invalidPackage', { detail: error.replace(/^.*INVALID_MODPACK: /, '') });
            if (error.includes('UNVERIFIED_REFERENCES')) return t('errors.unverifiedReferences', { detail: error.replace(/^.*UNVERIFIED_REFERENCES: /, '') });
            return t('errors.failedValidateModpack');
        };

        try {
            // 1. Validate ZIP structure and check for missing mod URLs
            const validationResult = await validationService.validateModpackZip(file);
            if (isStale()) return false;
            if (!validationResult.success) {
                console.error('Modpack validation failed:', validationResult.error);
                return fail(describe(validationResult.error ?? ''));
            }
            if (validationResult.isPlain) {
                setValidationStatus('plain');
                return true;
            }

            // 2. Check for mods that need manual download (not in overrides)
            if (validationResult.modsWithoutUrl && validationResult.modsWithoutUrl.length > 0) {
                const missingMods = validationResult.modsWithoutUrl.filter(
                    mod => !validationResult.modsInOverrides?.includes(mod.fileName)
                );

                if (missingMods.length > 0) {
                    setValidationData({
                        modpackName: validationResult.manifest?.name || file.name,
                        modsWithoutUrl: missingMods,
                        modsInOverrides: validationResult.modsInOverrides || []
                    });
                    setShowValidationDialog(true);
                    // Don't return here, we still want to parse the manifest if possible, 
                    // but the dialog will block the user from proceeding until they fix it or cancel
                }
            }

            // 3. Parse manifest for metadata
            const parseResult = await service.parseManifestFromZip(file);
            if (isStale()) return false;
            if (!parseResult.success || !parseResult.data) {
                console.error('Manifest parse failed:', parseResult.error);
                return fail(t('errors.failedParseManifest'));
            }

            setValidationStatus('valid');
            setManifestParsed(true);
            if (onManifestParsed) {
                onManifestParsed(parseResult.data);
            }


            return true;
        } catch (error) {
            if (isStale()) return false;
            console.error('Error validating manifest:', error);
            return fail(t('errors.failedValidateModpack'));
        } finally {
            if (!isStale()) setIsParsing(false);
        }
    };

    const resetValidation = () => {
        latestRequest.current++;
        setIsParsing(false);
        setValidationStatus('idle');
        setValidationError(null);
        setValidationData(null);
        setShowValidationDialog(false);
        setManifestParsed(false);
    };

    return {
        isParsing,
        validationStatus,
        validationError,
        validationData,
        showValidationDialog,
        setShowValidationDialog,
        manifestParsed,
        validateAndParseManifest,
        resetValidation
    };
}
