import React, { useEffect, useState } from 'react';
import { useTranslation } from 'react-i18next';
import { History, Download, AlertTriangle, Calendar, Loader2, CheckCircle } from 'lucide-react';
import { useAnimation } from '../../../../contexts/AnimationContext';
import { useLauncher } from '../../../../contexts/LauncherContext';
import LauncherService from '../../../../services/launcherService';
import { ConfirmDialog } from '../../../Common/ConfirmDialog';

interface VersionsSectionProps {
    modpackId: string;
    currentVersion?: string;
    /** false for server modpacks (official/partner): an older version can't join the server */
    allowOtherVersions?: boolean;
}

interface VersionData {
    version: string;
    changelog: string;
    fileUrl: string;
    fileSize: number;
    fileSha256: string;
    minecraftVersion: string;
    modloaderVersion: string;
    createdAt: string;
}

const VersionsSection: React.FC<VersionsSectionProps> = ({ modpackId, currentVersion, allowOtherVersions = true }) => {
    const { t, i18n } = useTranslation();
    const { getAnimationClass, getAnimationStyle } = useAnimation();
    const { installModpackVersion, modpackStates } = useLauncher();
    const [versions, setVersions] = useState<VersionData[]>([]);
    const [isLoading, setIsLoading] = useState(true);
    const [error, setError] = useState<string | null>(null);
    const [installingVersion, setInstallingVersion] = useState<string | null>(null);

    // Modal state
    const [showConfirmDialog, setShowConfirmDialog] = useState(false);
    const [pendingVersion, setPendingVersion] = useState<VersionData | null>(null);

    // Load version history
    useEffect(() => {
        const loadVersions = async () => {
            setIsLoading(true);
            setError(null);
            try {
                const history = await LauncherService.getInstance().getModpackVersionHistory(modpackId);
                setVersions(history);
            } catch (err) {
                console.error('Failed to load version history:', err);
                setError(t('modpacks.versions.loadFailed'));
            } finally {
                setIsLoading(false);
            }
        };

        loadVersions();
    }, [modpackId]);

    const handleInstallClick = (version: VersionData) => {
        if (installingVersion) return;

        // Check if changing versions (downgrade or upgrade from current)
        const isVersionChange = currentVersion && version.version !== currentVersion;
        if (isVersionChange) {
            // Show confirmation modal
            setPendingVersion(version);
            setShowConfirmDialog(true);
        } else {
            // Direct install (no current version installed)
            performInstall(version);
        }
    };

    const performInstall = async (version: VersionData) => {
        setInstallingVersion(version.version);
        try {
            await installModpackVersion(modpackId, version);
        } catch (err) {
            console.error('Failed to install version:', err);
        } finally {
            setInstallingVersion(null);
        }
    };

    const handleConfirmInstall = () => {
        if (pendingVersion) {
            performInstall(pendingVersion);
        }
        setPendingVersion(null);
    };

    const handleCancelInstall = () => {
        setPendingVersion(null);
    };

    const formatDate = (dateString: string) => {
        try {
            return new Intl.DateTimeFormat(i18n.language, {
                year: 'numeric',
                month: 'long',
                day: 'numeric'
            }).format(new Date(dateString));
        } catch {
            return dateString;
        }
    };

    const modpackState = modpackStates[modpackId];
    const isInstalling = modpackState && ['installing', 'updating', 'repairing', 'reinstalling'].includes(modpackState.status);
    // No version change while the game is open either: Windows locks the jars and the
    // instance ends up half changed
    const isBusy = isInstalling || (modpackState && ['launching', 'running', 'stopping', 'removing'].includes(modpackState.status));
    const installProgress = modpackState?.progress?.percentage ?? 0;
    const installMessage = modpackState?.progress?.generalMessage || modpackState?.progress?.detailMessage || '';

    return (
        <>
            <div
                className={`space-y-4 ${getAnimationClass('transition-all duration-200')}`}
                style={getAnimationStyle({
                    animation: `fadeInUp 0.3s ease-out 0.1s backwards`
                })}
            >
                {isLoading ? (
                    <div className="flex flex-col items-center justify-center py-12 text-dark-400">
                        <Loader2 className="w-8 h-8 animate-spin mb-3 text-lumina-500" />
                        <p>{t('common.loading')}</p>
                    </div>
                ) : error ? (
                    <div className="flex flex-col items-center justify-center py-12 text-red-400">
                        <AlertTriangle className="w-12 h-12 mb-3" />
                        <p>{error}</p>
                    </div>
                ) : versions.length === 0 ? (
                    <div className="text-center py-12">
                        <History className="w-12 h-12 text-dark-400 mx-auto mb-4" />
                        <h3 className="text-lg font-semibold text-white mb-2">{t('modpacks.versions.noVersions')}</h3>
                        <p className="text-dark-400">{t('modpacks.versions.noHistoryAvailable')}</p>
                    </div>
                ) : (
                    <div className="grid grid-cols-1 gap-6">
                        <div className="space-y-4">
                            {versions.map((version) => {
                                const isCurrent = currentVersion === version.version;
                                const isInstallingThis = installingVersion === version.version;
                                const showProgress = isInstallingThis && isInstalling;

                                return (
                                    <div
                                        key={version.version}
                                        className={`bg-surface border border-line rounded-xl p-5 transition-all duration-300 hover:border-lumina-500/30 group ${isCurrent ? 'ring-1 ring-success-solid/30' : ''
                                            }`}
                                    >
                                        {/* Header row with version info and button */}
                                        <div className="flex flex-col sm:flex-row sm:items-start justify-between gap-4 mb-3">
                                            <div className="flex-1 min-w-0 space-y-3">
                                                <div className="flex flex-wrap items-center gap-3">
                                                    <h4 className="text-xl font-bold text-fg tracking-tight">
                                                        v{version.version.replace(/^v/i, '')}
                                                    </h4>

                                                    {isCurrent && (
                                                        <span className="badge badge-success gap-1.5 rounded-full font-bold">
                                                            <CheckCircle className="w-3 h-3" aria-hidden="true" />
                                                            {t('modpacks.versions.current').toUpperCase()}
                                                        </span>
                                                    )}

                                                    <div className="badge badge-neutral gap-1.5">
                                                        <Calendar className="w-3.5 h-3.5" aria-hidden="true" />
                                                        {formatDate(version.createdAt)}
                                                    </div>
                                                </div>

                                                {(version.minecraftVersion || version.modloaderVersion) && (
                                                    <div className="flex flex-wrap gap-2 font-mono uppercase tracking-wider">
                                                        {version.minecraftVersion && (
                                                            <span className="badge badge-brand">
                                                                Minecraft {version.minecraftVersion}
                                                            </span>
                                                        )}
                                                        {version.modloaderVersion && (
                                                            <span className="badge badge-neutral">
                                                                {version.modloaderVersion}
                                                            </span>
                                                        )}
                                                    </div>
                                                )}
                                            </div>

                                            <div className="flex-shrink-0">
                                                {!isCurrent && !allowOtherVersions ? (
                                                    <span className="text-xs text-fg-muted max-w-[10rem] text-right block">
                                                        {t('modpacks.versions.lockedToServer')}
                                                    </span>
                                                ) : !isCurrent ? (
                                                    <button
                                                        onClick={() => handleInstallClick(version)}
                                                        disabled={isBusy || installingVersion !== null}
                                                        className={`flex items-center justify-center p-3 rounded-lg font-bold transition-all shadow-md ${isBusy
                                                            ? 'bg-dark-700 text-dark-400 cursor-not-allowed'
                                                            : 'bg-lumina-600 hover:bg-lumina-500 text-white hover:shadow-lumina-500/20 hover:scale-[1.02] active:scale-[0.98]'
                                                            }`}
                                                    >
                                                        {isInstallingThis ? (
                                                            <Loader2 className="w-5 h-5 animate-spin" />
                                                        ) : (
                                                            <Download className="w-5 h-5" />
                                                        )}
                                                    </button>
                                                ) : (
                                                    <button
                                                        disabled
                                                        className="flex items-center justify-center gap-2 px-4 py-2.5 rounded-lg font-bold bg-green-600/10 text-green-400 border border-green-600/30 cursor-default text-sm"
                                                    >
                                                        <CheckCircle className="w-4 h-4" />
                                                        <span>{t('modpacks.versions.installed')}</span>
                                                    </button>
                                                )}
                                            </div>
                                        </div>

                                        {/* Changelog - full width */}
                                        {version.changelog && (
                                            <div className="text-sm text-dark-300 bg-dark-900/40 p-4 rounded-lg border border-dark-700/20 leading-relaxed whitespace-pre-wrap">
                                                {version.changelog}
                                            </div>
                                        )}

                                        {/* Installation Progress - full width */}
                                        {showProgress && (
                                            <div className="mt-4 space-y-2 animate-in fade-in duration-300">
                                                <div className="flex items-center justify-between text-sm">
                                                    <span className="text-lumina-400 font-medium">
                                                        {installMessage || t('modpacks.installing')}
                                                    </span>
                                                    <span className="text-dark-400 font-mono">
                                                        {installProgress > 0 ? `${Math.round(installProgress)}%` : ''}
                                                    </span>
                                                </div>
                                                <div className="w-full h-2 bg-dark-900/60 rounded-full overflow-hidden border border-dark-700/30">
                                                    <div
                                                        className="h-full bg-gradient-to-r from-lumina-600 to-lumina-400 rounded-full transition-all duration-300 ease-out"
                                                        style={{ width: `${Math.max(installProgress, 0)}%` }}
                                                    />
                                                </div>
                                            </div>
                                        )}
                                    </div>
                                );
                            })}
                        </div>
                    </div>
                )}
            </div>

            {/* Confirmation Modal */}
            <ConfirmDialog
                open={showConfirmDialog}
                onConfirm={() => { setShowConfirmDialog(false); handleConfirmInstall(); }}
                onCancel={() => { setShowConfirmDialog(false); handleCancelInstall(); }}
                title={t('modpacks.versions.changeVersionTitle')}
                message={t('modpacks.versions.confirmChange', { version: pendingVersion?.version || '' })}
                confirmLabel={t('modpacks.versions.install')}
                cancelLabel={t('common.cancel')}
                variant="default"
            />
        </>
    );
};

export default VersionsSection;

