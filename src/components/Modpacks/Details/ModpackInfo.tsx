import React from 'react';
import { useTranslation } from 'react-i18next';
import { Package, Cpu, HardDrive, Server } from 'lucide-react';
import type { Modpack } from '../../../types/launcher';
import { useAnimation } from '../../../contexts/AnimationContext';

interface ModpackInfoProps {
  modpack: Modpack;
}

const ModpackInfo: React.FC<ModpackInfoProps> = ({ modpack }) => {
  const { t } = useTranslation();
  const { getAnimationClass, getAnimationStyle } = useAnimation();

  const getModloaderDisplayName = (modloader: string | undefined) => {
    if (!modloader) return '—';

    const modloaderMappings: { [key: string]: string } = {
      'forge': 'Forge',
      'fabric': 'Fabric',
      'quilt': 'Quilt',
      'neoforge': 'NeoForge',
      'vanilla': 'Vanilla'
    };

    return modloaderMappings[modloader.toLowerCase()] || modloader;
  };

  const isVanillaServer = modpack.modloader?.toLowerCase() === 'vanilla' && modpack.gamemode?.toLowerCase() === 'server';

  return (
    <div className="space-y-6">
      {/* Installation Card */}
      <div
        className={`bg-surface rounded-xl p-6 border border-line transition-all duration-75 ${getAnimationClass('', 'hover:border-lumina-400/30')
          }`}
        style={{
          animation: 'fadeInUp 0.15s ease-out 0.05s backwards',
          ...getAnimationStyle({})
        }}
      >
        <h2 className="text-xl font-bold text-fg mb-4">{t('modpacks.installation')}</h2>
        <div className="space-y-4">
          {modpack.version && (
            <div className="flex items-center justify-between">
              <div className="flex items-center space-x-2 text-fg-secondary">
                <Package className="w-4 h-4" aria-hidden="true" />
                <span>{t('modpacks.version')}</span>
              </div>
              <span className="text-fg">v{modpack.version.replace(/^v/i, '')}</span>
            </div>
          )}
          <div className="flex items-center justify-between">
            <div className="flex items-center space-x-2 text-fg-secondary">
              <Cpu className="w-4 h-4" aria-hidden="true" />
              <span>{t('modpacks.modloader')}</span>
            </div>
            <div className="text-right">
              <div className="text-fg font-medium">
                {getModloaderDisplayName(modpack.modloader)} {modpack.modloaderVersion && `${modpack.modloaderVersion}`}
              </div>
              <div className="text-sm text-fg-muted">Minecraft {modpack.minecraftVersion}</div>
            </div>
          </div>
          {modpack.gamemode && (
            <div className="flex items-center justify-between">
              <div className="flex items-center space-x-2 text-fg-secondary">
                <HardDrive className="w-4 h-4" aria-hidden="true" />
                <span>{t('modpacks.gamemode')}</span>
              </div>
              <span className="text-fg">{modpack.gamemode}</span>
            </div>
          )}
        </div>
      </div>

      {/* Server Info */}
      {isVanillaServer && modpack.ip && (
        <div
          className={`bg-surface rounded-xl p-6 border border-line transition-all duration-200 ${getAnimationClass('', 'hover:border-lumina-400/30')
            }`}
          style={getAnimationStyle({})}
        >
          <h3 className="text-xl font-bold text-fg mb-4">{t('modpacks.serverInfo')}</h3>
          <div className="space-y-4">
            <div className="flex items-center justify-between">
              <div className="flex items-center space-x-2 text-fg-secondary">
                <Server className="w-4 h-4" aria-hidden="true" />
                <span>{t('modpacks.serverIPLabel')}</span>
              </div>
              <code className="text-accent bg-app px-3 py-1 rounded-lg text-sm select-text">
                {modpack.ip}
              </code>
            </div>
          </div>
        </div>
      )}
    </div>
  );
};

export default ModpackInfo; 