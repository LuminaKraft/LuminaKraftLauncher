import React, { useState, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowLeft, Download, Clock, Users, Terminal, Info, Image, History, Loader2 } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import LogsSection from './Details/Sections/LogsSection';
import ScreenshotsSection from './Details/Sections/ScreenshotsSection';
import VersionsSection from './Details/Sections/VersionsSection';
import { TierSelector } from './TierSelector';
import { listen } from '@tauri-apps/api/event';
import type { Modpack, ModpackState, ProgressInfo } from '../../types/launcher';
import { useLauncher } from '../../contexts/LauncherContext';
import { useAnimation } from '../../contexts/AnimationContext';
import LauncherService from '../../services/launcherService';
import { useBatchedLogs } from '../../hooks/useBatchedLogs';

import ModpackActions from './Details/ModpackActions';
import ModpackInfo from './Details/ModpackInfo';
import ModpackRequirements from './Details/ModpackRequirements';
import ModpackFeatures from './Details/ModpackFeatures';
import ModpackScreenshotGallery from './Details/ModpackScreenshotGallery';
import ProfileOptionsModal from './ProfileOptionsModal';

interface ModpackDetailsProps {
  modpack: Modpack;
  state: ModpackState & {
    progress?: ProgressInfo;
  };
  onBack: () => void;
  features?: any[] | null;
  isReadOnly?: boolean; // Read-only mode: hide management actions
  onModpackUpdated?: (_updates: { name?: string; logo?: string; backgroundImage?: string }) => void; // Called when modpack is updated
  onNavigate?: (_section: string, _modpackId?: string) => void;
  isLoadingDetails?: boolean;
  /** Shown next to a list (wide My Modpacks): no back button */
  embedded?: boolean;
}

const ModpackDetailsRefactored: React.FC<ModpackDetailsProps> = ({ modpack, state, onBack, isReadOnly = false, onModpackUpdated, onNavigate, isLoadingDetails = false, embedded = false }) => {
  const { t } = useTranslation();
  const { modpackStates } = useLauncher();
  const { getAnimationClass, getAnimationStyle } = useAnimation();
  const launcherService = LauncherService.getInstance();

  const liveState = modpackStates[modpack.id] || state;

  // Logs state
  const { logs, push: pushLog, clear: clearLogs } = useBatchedLogs(500, 250);
  const [activeTab, setActiveTab] = useState<'content' | 'logs' | 'screenshots' | 'versions'>('content');
  // Logo URL that failed to load: show the letter fallback instead (reset when the logo changes)
  const [failedLogo, setFailedLogo] = useState<string | null>(null);

  // Stats state
  const [stats, setStats] = useState({
    totalDownloads: 0,
    totalPlaytime: 0,
    activePlayers: 0,
    userPlaytime: 0
  });
  const [isLoadingStats, setIsLoadingStats] = useState(true);

  // Profile Options Modal state
  const [showProfileOptions, setShowProfileOptions] = useState(false);
  const [instanceMetadata, setInstanceMetadata] = useState<any>(null);

  // Load instance metadata when component mounts or modpack changes
  useEffect(() => {
    const loadMetadata = async () => {
      if (liveState.installed) {
        try {
          const metadataJson = await invoke<string | null>('get_instance_metadata', {
            modpackId: modpack.id
          });

          if (metadataJson) {
            setInstanceMetadata(JSON.parse(metadataJson));
          }
        } catch (error) {
          console.error('Failed to load instance metadata:', error);
        }
      }
    };

    loadMetadata();
  }, [liveState.installed, liveState.status, modpack.id]);

  // Load stats from database
  useEffect(() => {
    const loadStats = async () => {
      setIsLoadingStats(true);
      try {
        const [modpackStats, userStats] = await Promise.all([
          launcherService.getModpackStats(modpack.id),
          launcherService.getUserModpackStats(modpack.id)
        ]);

        setStats({
          totalDownloads: modpackStats?.totalDownloads || 0,
          totalPlaytime: modpackStats?.totalPlaytime || 0,
          activePlayers: modpackStats?.activePlayers || 0,
          userPlaytime: userStats?.playtimeHours || 0
        });
      } catch (error) {
        console.error('Error loading stats:', error);
      } finally {
        setIsLoadingStats(false);
      }
    };

    loadStats();
  }, [modpack.id]);

  React.useEffect(() => {
    // listen() is async: if the page closes (or the modpack changes) before it resolves,
    // the cleanup has already run and the listener would stay registered forever,
    // feeding lines into a page that no longer exists
    let disposed = false;
    const unlisteners: Array<() => void> = [];
    const keep = (unlisten: () => void) => {
      if (disposed) unlisten();
      else unlisteners.push(unlisten);
    };
    const setup = async () => {
      try {
        // Rust sends the game's lines in groups (minecraft-log-batch-<id>); the page keeps the
        // last 500 and re-renders at most every 250 ms
        keep(await listen<string[]>(`minecraft-log-batch-${modpack.id}`, (event) => {
          if (!Array.isArray(event.payload)) return;
          for (const line of event.payload) pushLog(line);
        }));

        // Clear logs when the instance (re)starts
        keep(await listen(`minecraft-started-${modpack.id}`, () => {
          clearLogs();
        }));
      } catch (err) {
        console.error('Failed to listen logs', err);
      }
    };
    setup();
    return () => {
      disposed = true;
      unlisteners.forEach(unlisten => unlisten());
    };
  }, [modpack.id, pushLog, clearLogs]);

  // Use modpack fields directly (translations/features are now in modpack details)
  // Use modpack.name as source of truth - it's updated immediately when edited
  const displayName = modpack.name;
  const displayDescription = modpack.description;
  // Defensive: always use features from modpack details, fallback to []
  const resolvedFeatures = Array.isArray((modpack as any).features) ? (modpack as any).features : [];

  const reloadInstanceMetadata = async () => {
    try {
      const metadataJson = await invoke<string | null>('get_instance_metadata', {
        modpackId: modpack.id
      });

      if (metadataJson) {
        setInstanceMetadata(JSON.parse(metadataJson));
      }
    } catch (error) {
      console.error('Failed to reload instance metadata:', error);
    }
  };

  // Get server status badge (only New and Coming Soon, not Active/Inactive)
  const getServerStatusBadge = () => {
    // Priority: New > Coming Soon (don't show Active if it's New or Coming Soon)
    if (modpack.isNew) {
      return (
        <span className="inline-flex items-center px-3 py-1 rounded-full text-sm font-medium bg-green-600/40 text-green-300 border border-green-600/60">
          {t('modpacks.status.new')}
        </span>
      );
    }
    if (modpack.isComingSoon) {
      return (
        <span className="inline-flex items-center px-3 py-1 rounded-full text-sm font-medium bg-blue-600/40 text-blue-300 border border-blue-600/60">
          {t('modpacks.status.coming_soon')}
        </span>
      );
    }
    // Don't show Inactive or Active badges
    return null;
  };

  // Format playtime for display
  const formatPlaytime = (hours: number): string => {
    if (hours === 0) return '0h';
    if (hours < 1) return `${Math.round(hours * 60)}m`;
    return `${hours.toFixed(1)}h`;
  };

  // Different stats for read-only vs management mode
  const statsDisplay = isReadOnly
    ? [
      {
        icon: Download,
        value: isLoadingStats ? '...' : stats.totalDownloads.toString(),
        label: t('modpacks.downloads')
      },
      {
        icon: Users,
        value: isLoadingStats ? '...' : stats.activePlayers.toString(),
        label: t('modpacks.activePlayers')
      },
    ]
    : [
      {
        icon: Clock,
        value: isLoadingStats ? '...' : formatPlaytime(stats.userPlaytime),
        label: t('modpacks.playTime')
      },
      {
        icon: Users,
        value: isLoadingStats ? '...' : stats.activePlayers.toString(),
        label: t('modpacks.activePlayers')
      },
    ];

  const renderContentTab = () => (
    <>
      {/* Quick Stats */}
      <div className="grid grid-cols-3 gap-4 mb-8">
        {statsDisplay.map((stat, index) => (
          <div
            key={index}
            className={`bg-surface rounded-xl p-4 border border-line group ${getAnimationClass('hover:border-lumina-400/50 transition-all duration-75', 'hover:scale-105')
              }`}
            style={getAnimationStyle({
              animation: `fadeInUp 0.15s ease-out ${index * 0.02}s backwards`
            })}
          >
            <stat.icon aria-hidden="true" className={`w-5 h-5 text-accent mb-2 ${getAnimationClass('transition-transform duration-150', 'group-hover:scale-105')
              }`} />
            <div className={`text-2xl font-bold text-fg ${getAnimationClass('transition-colors duration-150', 'group-hover:text-lumina-300')
              }`}>
              {stat.value}
            </div>
            <div className="text-sm text-fg-muted">{stat.label}</div>
          </div>
        ))}
      </div>

      {/* Screenshots - Only show in read-only mode */}
      {isReadOnly && modpack.images && modpack.images.length > 0 && (
        <ModpackScreenshotGallery
          images={modpack.images}
          modpackName={displayName}
        />
      )}

      {/* Features */}
      <ModpackFeatures features={resolvedFeatures} />

    </>
  );

  return (
    <div className="h-full w-full bg-app flex flex-col relative">
      {/* Back button - Fixed position */}
      {!embedded && <button
        type="button"
        onClick={onBack}
        className={`absolute top-6 left-6 z-dropdown flex items-center space-x-2 px-3 py-2 bg-app/80 backdrop-blur-sm text-fg-secondary hover:text-fg rounded-lg border border-line ${getAnimationClass('transition-all duration-75', 'hover:scale-105 hover:bg-surface-raised')
          }`}
        style={getAnimationStyle({})}
      >
        <ArrowLeft className="w-4 h-4" aria-hidden="true" />
        <span className="text-sm font-medium">{t('navigation.backToList')}</span>
      </button>}

      {/* Scrollable content */}
      <div className="flex-1 overflow-y-auto overflow-x-hidden">

        {/* Hero Section with banner or fallback gradient */}
        <div
          className={`relative h-80 flex flex-col justify-end p-8 text-white ${!modpack.backgroundImage ? 'bg-gradient-to-br from-lumina-700 to-lumina-900' : ''
            }`}
        >
          {/* Banner / fallback image */}
          {modpack.backgroundImage && (
            <div
              className="absolute inset-0 bg-center bg-cover"
              style={{
                backgroundImage: `url(${modpack.backgroundImage || modpack.images?.[0] || modpack.logo})`,
                opacity: 0.12
              }}
            />
          )}
          {/* Dark overlay for better text readability */}
          <div className="absolute inset-0 bg-black/40" />

          {/* Logo and Content */}
          <div className="relative z-10 flex items-start space-x-6">
            {/* Logo */}
            <div className="flex-shrink-0">
              <div
                className={`w-40 h-40 rounded-lg overflow-hidden flex items-center justify-center ${!modpack.logo || modpack.logo.length === 1 || failedLogo === modpack.logo
                  ? 'bg-gradient-to-br from-lumina-700 to-lumina-900'
                  : ''
                  }`}
                style={getAnimationStyle({
                  animation: `fadeInUp 0.15s ease-out 0.02s backwards`
                })}
              >
                {modpack.logo && modpack.logo.length === 1 ? (
                  // Show first letter for local modpacks
                  <div className="text-7xl font-bold text-white opacity-30">
                    {modpack.logo}
                  </div>
                ) : modpack.logo && failedLogo !== modpack.logo ? (
                  // Show logo image
                  <img
                    src={modpack.logo}
                    alt={displayName}
                    className="w-full h-full object-contain object-top"
                    onError={() => setFailedLogo(modpack.logo ?? null)}
                  />
                ) : (
                  // Show first letter when no logo
                  <div className="text-7xl font-bold text-white opacity-30">
                    {displayName.charAt(0).toUpperCase()}
                  </div>
                )}
              </div>
            </div>

            <div className="flex-1 min-w-0">
              <div className="flex flex-col sm:flex-row sm:items-start sm:justify-between gap-4">
                <div className="min-w-0 flex-1">
                  <h1
                    className={`text-4xl font-bold text-fg mb-2 ${getAnimationClass('transition-all duration-75')
                      }`}
                    style={getAnimationStyle({
                      animation: `fadeInUp 0.15s ease-out 0.05s backwards`
                    })}
                  >
                    <div className="flex items-center space-x-3">
                      <span>{displayName}</span>
                      {isLoadingDetails && (
                        <Loader2 className="w-5 h-5 text-accent animate-spin" aria-hidden="true" />
                      )}
                    </div>
                  </h1>
                  <p
                    className={`text-lg text-fg-secondary leading-relaxed ${getAnimationClass('transition-all duration-75')
                      }`}
                    style={getAnimationStyle({
                      animation: `fadeInUp 0.15s ease-out 0.1s backwards`
                    })}
                  >
                    {displayDescription}
                  </p>
                </div>
                <div
                  className="flex-shrink-0"
                  style={getAnimationStyle({
                    animation: `fadeInUp 0.15s ease-out 0.15s backwards`
                  })}
                >
                  {getServerStatusBadge()}
                </div>
              </div>
            </div>
          </div>
        </div>

        {/* Main Content */}
        <div className="container mx-auto px-6 py-8">
          <div className="grid grid-cols-1 lg:grid-cols-3 gap-8">
            {/* Mobile Actions First */}
            <div
              className={`lg:hidden ${getAnimationClass('transition-all duration-75')}`}
              style={getAnimationStyle({
                animation: `fadeInUp 0.15s ease-out 0.05s backwards`
              })}
            >
              <ModpackActions
                modpack={modpack}
                state={liveState}
                isReadOnly={isReadOnly}
                showProfileOptions={showProfileOptions}
                setShowProfileOptions={setShowProfileOptions}
                onNavigate={onNavigate}
              />
            </div>

            {/* Left Column - Main Info */}
            <div className="lg:col-span-2 space-y-8">
              {/* Tab Navigation */}
              <div
                className={`flex flex-wrap gap-1 bg-surface p-1 rounded-lg ${getAnimationClass('transition-all duration-75')
                  }`}
                style={getAnimationStyle({
                  animation: `fadeInUp 0.15s ease-out 0.05s backwards`
                })}
              >
                <button
                  type="button"
                  aria-pressed={activeTab === 'content'}
                  onClick={() => setActiveTab('content')}
                  className={`flex items-center space-x-2 px-4 py-2 rounded-md font-medium transition-all duration-75 ${activeTab === 'content'
                    ? 'bg-primary text-fg shadow-lg'
                    : 'text-fg-secondary hover:text-fg hover:bg-surface-raised'
                    }`}
                >
                  <Info className="w-4 h-4" />
                  <span>{t('modpacks.information')}</span>
                </button>
                {/* Screenshots Tab Button - Only show in read-only mode */}
                {isReadOnly && (
                  <button
                    type="button"
                    aria-pressed={activeTab === 'screenshots'}
                    onClick={() => setActiveTab('screenshots')}
                    className={`flex items-center space-x-2 px-4 py-2 rounded-md font-medium transition-all duration-75 ${activeTab === 'screenshots'
                      ? 'bg-primary text-fg shadow-lg'
                      : 'text-fg-secondary hover:text-fg hover:bg-surface-raised'
                      }`}
                  >
                    <Image className="w-4 h-4" />
                    <span>{t('modpacks.screenshots')}</span>
                    {modpack.images && modpack.images.length > 0 && (
                      <span className="bg-lumina-400 text-black text-xs px-1.5 py-0.5 rounded-full min-w-[20px] text-center">
                        {modpack.images.length}
                      </span>
                    )}
                  </button>
                )}
                {/* Logs Tab - Only show when NOT in read-only mode */}
                {!isReadOnly && (
                  <button
                    type="button"
                    aria-pressed={activeTab === 'logs'}
                    onClick={() => setActiveTab('logs')}
                    className={`flex items-center space-x-2 px-4 py-2 rounded-md font-medium transition-all duration-75 ${activeTab === 'logs'
                      ? 'bg-primary text-fg shadow-lg'
                      : 'text-fg-secondary hover:text-fg hover:bg-surface-raised'
                      }`}
                  >
                    <Terminal className="w-4 h-4" />
                    <span>{t('modpacks.logs')}</span>
                    {logs.length > 0 && (
                      <span className="bg-green-500 text-black text-xs px-1.5 py-0.5 rounded-full min-w-[20px] text-center">
                        {logs.length}
                      </span>
                    )}
                  </button>
                )}
                {/* Versions Tab - Only show in Explore mode (read-only) */}
                {isReadOnly && (
                  <button
                    type="button"
                    aria-pressed={activeTab === 'versions'}
                    onClick={() => setActiveTab('versions')}
                    className={`flex items-center space-x-2 px-4 py-2 rounded-md font-medium transition-all duration-75 ${activeTab === 'versions'
                      ? 'bg-primary text-fg shadow-lg'
                      : 'text-fg-secondary hover:text-fg hover:bg-surface-raised'
                      }`}
                  >
                    <History className="w-4 h-4" />
                    <span>{t('modpacks.versions.title')}</span>
                  </button>
                )}
              </div>

              {/* Tab Content */}
              <div className="min-h-[min(400px,50vh)]">
                {activeTab === 'content' && renderContentTab()}
                {activeTab === 'logs' && <LogsSection logs={logs} modpackId={modpack.id} />}
                {activeTab === 'screenshots' && <ScreenshotsSection images={modpack.images} modpackName={displayName} />}
                {activeTab === 'versions' && (
                  <VersionsSection
                    modpackId={modpack.id}
                    currentVersion={liveState.installed ? (instanceMetadata?.version || modpack.version) : undefined}
                    allowOtherVersions={modpack.category !== 'official' && modpack.category !== 'partner'}
                  />
                )}
              </div>
            </div>

            {/* Right Column - Desktop Actions */}
            <div className="hidden lg:block">
              <div
                className={`space-y-6 ${getAnimationClass('transition-all duration-75')}`}
                style={getAnimationStyle({
                  animation: `fadeInUp 0.15s ease-out 0.1s backwards`
                })}
              >
                <ModpackActions
                  modpack={modpack}
                  state={liveState}
                  isReadOnly={isReadOnly}
                  showProfileOptions={showProfileOptions}
                  setShowProfileOptions={setShowProfileOptions}
                  onNavigate={onNavigate}
                />
                <TierSelector
                  modpackId={modpack.id}
                  installed={liveState.installed}
                  reloadKey={instanceMetadata?.installedAt}
                  disabled={liveState.status === 'running' || liveState.downloading}
                />
                <ModpackInfo modpack={modpack} />
                {/* System Requirements - Only show in read-only mode */}
                {isReadOnly && <ModpackRequirements modpack={modpack} />}
              </div>
            </div>
          </div>
        </div>
      </div>
      {/* End of scrollable content */}

      {/* Profile Options Modal - Outside scrollable area */}
      <ProfileOptionsModal
        modpackId={modpack.id}
        modpackName={displayName}
        isOpen={showProfileOptions}
        onClose={() => setShowProfileOptions(false)}
        isLocalModpack={!modpack.urlModpackZip}
        metadata={{
          ...instanceMetadata,
          // Merge protection flags from remote modpack data (takes precedence over local)
          allow_custom_mods: modpack.allowCustomMods,
          allow_custom_resourcepacks: modpack.allowCustomResourcepacks,
          category: modpack.category,
        }}
        onSaveComplete={reloadInstanceMetadata}
        onModpackUpdated={onModpackUpdated}
      />
    </div>
  );
};

export default ModpackDetailsRefactored; 