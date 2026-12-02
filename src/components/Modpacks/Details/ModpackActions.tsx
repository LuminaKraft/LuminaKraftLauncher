import React, { useState, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import {
  Download, Play, RefreshCw, Wrench, FolderOpen, Trash2,
  Loader2, StopCircle, Globe, AlertTriangle, Settings, Clock, Info, XCircle
} from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import type { Modpack, ModpackState, ProgressInfo } from '../../../types/launcher';
import { useLauncherActions } from '../../../contexts/LauncherContext';
import { useAnimation } from '../../../contexts/AnimationContext';
import { ConfirmDialog } from '../../Common/ConfirmDialog';
import LauncherService from '../../../services/launcherService';
import { UnknownErrorModal } from '../../UnknownErrorModal';

// Helper component for clickable error message with modal
const ErrorMessageClickable: React.FC<{ error: string; modpackId: string }> = ({ error, modpackId }) => {
  const [showModal, setShowModal] = useState(false);
  return (
    <>
      <button
        onClick={() => setShowModal(true)}
        className="p-3 bg-red-600/20 border border-red-600/30 rounded-lg w-full text-left hover:bg-red-600/30 transition-colors cursor-pointer group"
      >
        <div className="flex items-center space-x-2">
          <AlertTriangle className="w-4 h-4 text-red-500 flex-shrink-0" />
          <span className="text-red-400 text-sm flex-1 line-clamp-2">{error}</span>
          <Info className="w-4 h-4 text-red-400 opacity-50 group-hover:opacity-100 transition-opacity flex-shrink-0" />
        </div>
      </button>
      <UnknownErrorModal
        isOpen={showModal}
        onClose={() => setShowModal(false)}
        modpackId={modpackId}
        errorMessage={error}
      />
    </>
  );
};

interface ModpackActionsProps {
  modpack: Modpack;
  state: ModpackState & {
    progress?: ProgressInfo;
  };
  isReadOnly?: boolean; // Home/Explore: no management menu; Install also navigates to My Modpacks
  showProfileOptions?: boolean;
  setShowProfileOptions?: (_show: boolean) => void;
  onNavigate?: (_section: string, _modpackId?: string) => void;
}

const ModpackActions: React.FC<ModpackActionsProps> = ({
  modpack,
  state,
  isReadOnly = false,
  setShowProfileOptions = () => { },
  onNavigate
}) => {
  const { t } = useTranslation();
  const { installModpack, updateModpack, launchModpack, repairModpack, removeModpack, stopInstance } = useLauncherActions();
  const { getAnimationClass, getAnimationStyle } = useAnimation();
  const [showRemoveDialog, setShowRemoveDialog] = useState(false);
  const [isRemoving, setIsRemoving] = useState(false);

  const requiresModpack = !!modpack.urlModpackZip;

  const copyToClipboard = async (text: string) => {
    try {
      await navigator.clipboard.writeText(text);
    } catch (error) {
      console.error('Error copying to clipboard:', error);
    }
  };

  const getStatusInfo = () => {
    const hasValidIp = modpack.ip && modpack.ip.trim() !== '';

    // Check if Coming Soon - disable downloads
    if (modpack.isComingSoon) {
      return {
        icon: Clock,
        label: t('modpacks.comingSoon'),
        bgColor: 'bg-gray-600/50 cursor-not-allowed',
        textColor: 'text-gray-400',
        action: () => { },
        disabled: true
      };
    }

    // Home/Explore: installing from here also takes the player to My Modpacks.
    // Every other state uses the normal buttons below, so an installed modpack shows
    // Play (or Update) instead of a grey "Installed" label.
    if (isReadOnly && state.status === 'not_installed') {
      // Not installed in read-only mode - install and navigate to my-modpacks
      return {
        icon: Download,
        label: t('modpacks.install'),
        bgColor: 'bg-primary hover:bg-primary-hover',
        textColor: 'text-white',
        action: async () => {
          // Save full modpack data to localStorage so MyModpacksPage can use it during installation
          let modpackToSave = modpack;
          const uuidRegex = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

          if (!modpack.backgroundImage && uuidRegex.test(modpack.id)) {
            try {
              const data = await LauncherService.getInstance().fetchModpacksData();
              const fullModpack = data.modpacks.find(m => m.id === modpack.id);
              if (fullModpack && fullModpack.backgroundImage) {
                modpackToSave = { ...modpack, ...fullModpack };
              }
            } catch (e) {
              console.error('Failed to fetch full modpack metadata:', e);
            }
          }

          try {
            localStorage.setItem(`installing_modpack_${modpack.id}`, JSON.stringify(modpackToSave));
          } catch (error) {
            console.error('Failed to save modpack to localStorage:', error);
          }

          // Wait for installModpack and only navigate if it started successfully
          const started = await installModpack(modpack.id);
          if (started) {
            onNavigate?.('my-modpacks', modpack.id);
          }
        },
        disabled: false
      };
    }

    switch (state.status) {
      case 'not_installed':
        return {
          icon: Download,
          label: t('modpacks.install'),
          bgColor: 'bg-primary hover:bg-primary-hover',
          textColor: 'text-white',
          action: () => installModpack(modpack.id)
        };
      case 'installed':
        return {
          icon: Play,
          label: t('modpacks.play'),
          bgColor: 'bg-green-600 hover:bg-green-700',
          textColor: 'text-white',
          action: () => launchModpack(modpack.id)
        };
      case 'outdated':
        // Update first: playing an old version gets the player into a server with
        // mismatched mods (or blocked by the version check), same as the modpack card
        return {
          icon: RefreshCw,
          label: t('modpacks.update'),
          bgColor: 'bg-orange-600 hover:bg-orange-700',
          textColor: 'text-white',
          action: () => updateModpack(modpack.id)
        };
      case 'installing':
      case 'updating':
      case 'repairing':
      case 'reinstalling': {
        const labels: Record<string, string> = {
          'installing': t('modpacks.installing'),
          'updating': t('modpacks.updating'),
          'repairing': t('modpacks.repairing'),
          'reinstalling': t('modpacks.reinstalling')
        };
        const bgColors: Record<string, string> = {
          'installing': 'bg-primary/50 cursor-not-allowed',
          'updating': 'bg-orange-600/50 cursor-not-allowed',
          'repairing': 'bg-orange-600/50 cursor-not-allowed',
          'reinstalling': 'bg-red-600/50 cursor-not-allowed'
        };
        return {
          icon: Loader2,
          label: labels[state.status] || t('modpacks.installing'),
          bgColor: bgColors[state.status] || 'bg-primary/50 cursor-not-allowed',
          textColor: 'text-white/70',
          spinning: true,
          disabled: true
        };
      }
      case 'launching':
        return {
          icon: Loader2,
          label: t('modpacks.launching'),
          bgColor: 'bg-green-600/50 cursor-not-allowed',
          textColor: 'text-white/70',
          spinning: true,
          disabled: true
        };
      case 'running':
        return {
          icon: StopCircle,
          label: t('modpacks.stop'),
          bgColor: 'bg-red-600 hover:bg-red-700',
          textColor: 'text-white',
          action: () => stopInstance(modpack.id),
          disabled: false
        };
      case 'stopping':
        return {
          icon: Loader2,
          label: t('modpacks.stopping'),
          bgColor: 'bg-red-600/50 cursor-not-allowed',
          textColor: 'text-white/70',
          spinning: true,
          disabled: true
        };
      case 'removing':
        return {
          icon: Loader2,
          label: t('modpacks.removing'),
          bgColor: 'bg-red-600/50 cursor-not-allowed',
          textColor: 'text-white/70',
          spinning: true,
          disabled: true
        };
      case 'error':
        if (state.failedFirstInstall) {
          return {
            icon: Download,
            label: t('modpacks.retryInstall'),
            bgColor: 'bg-primary hover:bg-primary-hover',
            textColor: 'text-white',
            action: () => installModpack(modpack.id)
          };
        }
        return {
          icon: Wrench,
          label: t('modpacks.repair'),
          bgColor: 'bg-orange-600 hover:bg-orange-700',
          textColor: 'text-white',
          action: () => repairModpack(modpack.id)
        };

      default:
        // Handle servers without modpack
        // If has IP: show connect button
        if (!requiresModpack && hasValidIp) {
          return {
            icon: Globe,
            label: `${t('modpacks.connect')} ${modpack.ip}`,
            bgColor: 'bg-primary hover:bg-primary-hover',
            textColor: 'text-white',
            action: () => copyToClipboard(modpack.ip!),
            disabled: false
          };
        }

        // If no modpack and no IP: show not available
        if (!requiresModpack && !hasValidIp) {
          return {
            icon: AlertTriangle,
            label: t('modpacks.notAvailable'),
            bgColor: 'bg-gray-600/50 cursor-not-allowed',
            textColor: 'text-gray-400',
            action: () => { },
            disabled: true
          };
        }

        // Default: show install button for modpacks
        return {
          icon: Download,
          label: t('modpacks.install'),
          bgColor: 'bg-primary hover:bg-primary-hover',
          textColor: 'text-white',
          action: () => installModpack(modpack.id)
        };
    }
  };

  const getStepMessage = (step?: string): string => {
    if (!step) return '';

    const stepMappings: { [key: string]: string } = {
      'downloading_manifest': t('progress.downloadingManifest'),
      'processing_manifest': t('progress.readingManifest'),
      'downloading_mods': t('progress.preparingModDownloads'),
      'downloading_overrides': t('progress.downloadingOverrides'),
      'extracting_overrides': t('progress.extractingOverrides'),
      'installing_modloader': t('progress.installingModLoader'),
      'finalizing': t('progress.finalizing'),
      'complete': t('progress.complete')
    };

    return stepMappings[step] || step;
  };

  const handleRemove = async () => {
    setIsRemoving(true);
    try {
      await removeModpack(modpack.id);
      setShowRemoveDialog(false);
      // Navigate back to my-modpacks after successful removal
      onNavigate?.('my-modpacks');
    } catch (error) {
      console.error('Failed to remove instance:', error);
    } finally {
      setIsRemoving(false);
    }
  };

  const statusInfo = getStatusInfo();
  const Icon = statusInfo.icon;

  // Fake progress for the "launching" phase
  const [fakeLaunchProgress, setFakeLaunchProgress] = useState(0);

  useEffect(() => {
    let intervalId: ReturnType<typeof setInterval> | null = null;

    if (state.status === 'launching') {
      setFakeLaunchProgress(0);

      intervalId = setInterval(() => {
        setFakeLaunchProgress(prev => {
          if (prev >= 100) {
            if (intervalId) clearInterval(intervalId);
            return 100;
          }
          return prev + 2; // +2% cada 50 ms -> ~2.5 s
        });
      }, 50);
    } else {
      setFakeLaunchProgress(0);
    }

    return () => {
      if (intervalId) clearInterval(intervalId);
    };
  }, [state.status]);

  const displayedPercentage = state.status === 'launching'
    ? fakeLaunchProgress
    : state.progress?.percentage ?? 0;

  return (
    <>
      {/* Main Action Button */}
      <div className="space-y-4">
        <button
          onClick={statusInfo.action}
          disabled={statusInfo.disabled}
          className={`w-full flex items-center justify-center space-x-3 px-6 py-4 rounded-xl font-semibold text-lg transition-all duration-75 ${getAnimationClass('', 'hover:scale-[1.02] active:scale-[0.98]')
            } ${statusInfo.bgColor} ${statusInfo.textColor} shadow-lg disabled:opacity-50 disabled:cursor-not-allowed`}
          style={getAnimationStyle({})}
        >
          <Icon className={`w-6 h-6 ${statusInfo.spinning ? 'animate-spin' : ''}`} />
          <span>{statusInfo.label}</span>
        </button>

        {/* Progress Display */}
        {['installing', 'updating', 'repairing', 'reinstalling', 'launching'].includes(state.status) && state.progress && (
          <div className="space-y-3">
            {/* Progress header */}
            <div className="flex justify-between text-sm text-dark-300 mb-2">
              <span className="truncate">
                {state.progress.generalMessage || getStepMessage(state.progress.step) || statusInfo.label}
              </span>
              <span className="font-mono">{Math.round(displayedPercentage)}%</span>
            </div>

            {/* Progress Bar */}
            <div className="w-full bg-dark-700 rounded-full h-2 overflow-hidden shadow-inner">
              <div
                className="bg-gradient-to-r from-lumina-600 to-lumina-500 h-2 rounded-full transition-all duration-75 ease-out shadow-[0_0_10px_rgba(59,130,246,0.3)]"
                style={{ width: `${displayedPercentage}%` }}
              />
            </div>

            {/* Cancel: installs/updates can take minutes on slow connections */}
            {!isReadOnly && ['installing', 'updating', 'reinstalling'].includes(state.status) && (
              <button
                onClick={() => invoke('cancel_install', { modpackId: modpack.id }).catch(console.error)}
                className="w-full flex items-center justify-center space-x-2 px-3 py-2 rounded-lg border border-dark-600 hover:border-red-500/60 text-dark-300 hover:text-red-400 text-sm transition-colors duration-75"
              >
                <XCircle className="w-4 h-4" />
                <span>{t('modpacks.cancelInstall')}</span>
              </button>
            )}
          </div>
        )}

        {/* Error Message - Clickable to show modal */}
        {state.status === 'error' && state.error && (
          <ErrorMessageClickable error={state.error} modpackId={modpack.id} />
        )}

        {/* Secondary Actions - only in full management mode */}
        {!isReadOnly && ['installed', 'outdated', 'error'].includes(state.status) && (
          <div className="flex flex-col gap-2">
            {/* Profile Options Button (Full Width) */}
            <button
              onClick={() => setShowProfileOptions(true)}
              className={`w-full flex items-center justify-center space-x-2 px-3 py-2.5 rounded-lg bg-primary hover:bg-primary-hover text-fg transition-all duration-75 ${getAnimationClass('', 'hover:scale-[1.02]')
                } group`}
              style={getAnimationStyle({})}
            >
              <Settings className={`w-4 h-4 flex-shrink-0 transition-transform duration-75 ${getAnimationClass('', 'group-hover:rotate-90')
                }`} />
              <span className="text-sm font-medium">{t('profileOptions.button')}</span>
            </button>

            {/* Other Actions Row */}
            <div className="flex gap-2">
              <button
                onClick={() => LauncherService.getInstance().openInstanceFolder(modpack.id)}
                className={`flex-1 flex items-center justify-center space-x-2 px-3 py-2.5 rounded-lg bg-dark-700 hover:bg-dark-600 text-dark-300 hover:text-white transition-all duration-75 ${getAnimationClass('', 'hover:scale-[1.02]')
                  } min-w-0 group`}
                style={getAnimationStyle({})}
              >
                <FolderOpen className={`w-4 h-4 flex-shrink-0 transition-transform duration-75 ${getAnimationClass('', 'group-hover:scale-110')
                  }`} />
                <span className="truncate text-sm">{t('modpacks.openFolder')}</span>
              </button>
              <button
                onClick={() => setShowRemoveDialog(true)}
                className={`flex-1 flex items-center justify-center space-x-2 px-3 py-2.5 rounded-lg bg-red-600 hover:bg-red-700 text-white transition-all duration-75 ${getAnimationClass('', 'hover:scale-[1.02]')
                  } min-w-0 group`}
                style={getAnimationStyle({})}
              >
                <Trash2 className={`w-4 h-4 flex-shrink-0 transition-transform duration-75 ${getAnimationClass('', 'group-hover:scale-110')
                  }`} />
                <span className="truncate text-sm">{t('modpacks.remove')}</span>
              </button>
            </div>
          </div>
        )}
      </div>

      {/* Remove Confirmation Dialog */}
      <ConfirmDialog
        open={showRemoveDialog}
        title={t('modpacks.removeConfirmTitle')}
        message={t('modpacks.removeConfirmMessage', { name: modpack.name })}
        confirmLabel={t('modpacks.removeButton')}
        cancelLabel={t('app.cancel')}
        onConfirm={handleRemove}
        onCancel={() => setShowRemoveDialog(false)}
        loading={isRemoving}
        variant="danger"
      />
    </>
  );
};

export default ModpackActions; 