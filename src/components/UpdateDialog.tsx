import React from 'react';
import { useTranslation } from 'react-i18next';
import { Download, AlertCircle, ExternalLink, AlertTriangle } from 'lucide-react';
import { UpdateInfo } from '../services/updateService';
import { Modal } from './Common/Modal';
import { Button } from './Common/Button';

interface UpdateDialogProps {
  updateInfo: UpdateInfo;
  onClose: () => void;
  onDownload: () => void;
  isDownloading?: boolean;
  downloadProgress?: { current: number; total: number };
}

const UpdateDialog: React.FC<UpdateDialogProps> = ({
  updateInfo,
  onClose,
  onDownload,
  isDownloading = false,
  downloadProgress = { current: 0, total: 0 }
}) => {
  const { t } = useTranslation();

  const getPrereleaseTitle = () => {
    if (updateInfo.isPrerelease) {
      const version = updateInfo.latestVersion;
      if (version.includes('alpha')) {
        return t('update.alphaTitle');
      } else if (version.includes('beta')) {
        return t('update.betaTitle');
      } else if (version.includes('rc')) {
        return t('update.rcTitle');
      }
      return t('update.updateAvailable');
    }
    return t('update.updateAvailable');
  };

  const getPrereleaseDescription = () => {
    if (!updateInfo.isPrerelease) return '';
    const version = updateInfo.latestVersion;
    if (version.includes('alpha')) {
      return t('update.alphaDesc');
    } else if (version.includes('beta')) {
      return t('update.betaDesc');
    } else if (version.includes('rc')) {
      return t('update.rcDesc');
    }
    return t('update.prereleaseBanner');
  };

  const Icon = updateInfo.isPrerelease ? AlertCircle : Download;

  return (
    <Modal
      open
      onClose={onClose}
      dismiss="none"
      title={getPrereleaseTitle()}
      footer={
        <>
          <Button type="button" variant="secondary" onClick={onClose} disabled={isDownloading}>
            {t('update.later')}
          </Button>
          <Button type="button" icon={isDownloading ? undefined : Download} onClick={onDownload} loading={isDownloading}>
            {isDownloading ? (
              downloadProgress.total > 0 ? (
                <>
                  <span className="text-sm">
                    {Math.round((downloadProgress.current / downloadProgress.total) * 100)}%
                  </span>
                  <span>{t('progress.installing')}</span>
                </>
              ) : (
                <span>{t('progress.preparing', 'Preparando...')}</span>
              )
            ) : (
              t('update.installUpdate')
            )}
          </Button>
        </>
      }
    >
      <div className="space-y-4">
        <Icon className={`h-6 w-6 ${updateInfo.isPrerelease ? 'text-warning' : 'text-accent'}`} aria-hidden="true" />

        {updateInfo.isPrerelease && (
          <div className="p-3 bg-warning/10 border border-warning/30 text-warning rounded-lg flex items-center">
            <AlertTriangle className="w-4 h-4 mr-2 flex-shrink-0" aria-hidden="true" />
            <span className="text-sm">
              {t('update.prereleaseBanner')}
            </span>
          </div>
        )}

        <p className="text-fg-secondary">
          {updateInfo.isPrerelease ? getPrereleaseDescription() : t('update.newVersionDesc')}
        </p>

        <div className="bg-surface-raised rounded-lg p-4">
          <div className="flex justify-between items-center mb-2">
            <span className="text-fg-secondary">{t('update.currentVersion')}</span>
            <span className="text-fg font-mono">{updateInfo.currentVersion}</span>
          </div>
          <div className="flex justify-between items-center">
            <span className="text-fg-secondary">{t('update.latestVersion')}</span>
            <span className="text-accent font-mono font-semibold">{updateInfo.latestVersion}</span>
          </div>
        </div>

        {updateInfo.releaseNotes && (
          <div className="bg-surface-raised rounded-lg p-4">
            <h3 className="text-fg font-semibold mb-2">{t('update.whatsNew')}</h3>
            <div className="text-fg-secondary text-sm max-h-32 overflow-y-auto">
              {updateInfo.releaseNotes.split('\n').slice(0, 5).map((line, index) => (
                <p key={index} className="mb-1">{line}</p>
              ))}
            </div>
          </div>
        )}

        <p className="text-fg-muted text-sm">
          {t('update.downloadNote')}
        </p>

        <div className="text-center">
          <p className="text-fg-muted text-xs">
            {t('update.platform', { platform: updateInfo.platform })}
          </p>
          <a
            href="https://github.com/LuminaKraft/LuminaKraftLauncher/releases/latest"
            target="_blank"
            rel="noopener noreferrer"
            className="text-fg-muted hover:text-accent text-xs inline-flex items-center mt-1 transition-colors"
          >
            <ExternalLink className="w-3 h-3 mr-1" aria-hidden="true" />
            {t('update.viewOnGithub')}
          </a>
        </div>
      </div>
    </Modal>
  );
};

export default UpdateDialog; 