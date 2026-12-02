import React, { useState, useRef, useLayoutEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { Search, RefreshCw } from 'lucide-react';
import { useLauncher } from '../../contexts/LauncherContext';
import { useAnimation } from '../../contexts/AnimationContext';
import ModpackCard from './ModpackCard';
import { ExploreFilters, EMPTY_EXPLORE_FILTERS, modpackMatchesFilters, type ExploreFilterState } from './ExploreFilters';
import { Button } from '../Common/Button';
import { IconButton } from '../Common/IconButton';
import { ErrorMessage } from '../Common/ErrorMessage';
import ModpackDetailsRefactored from './ModpackDetailsRefactored';
import LauncherService from '../../services/launcherService';
import { useStableCallback } from '../../hooks/useStableCallback';

import type { Modpack } from '../../types/launcher';

// Shared by every card without a state yet: a new object per render would defeat ModpackCard's memo
const NOT_INSTALLED_STATE = {
  status: 'not_installed' as const,
  installed: false,
  downloading: false,
  progress: {
    percentage: 0,
    downloaded: 0,
    total: 0,
    speed: 0,
    currentFile: '',
    downloadSpeed: '',
    eta: '',
    phase: ''
  },
  features: []
};

interface ModpacksPageProps {
  initialModpackId?: string;
  onNavigate?: (_section: string, _modpackId?: string) => void;
}

const ModpacksPage: React.FC<ModpacksPageProps> = ({ initialModpackId, onNavigate }) => {
  const { t } = useTranslation();
  const { getAnimationClass, getAnimationStyle, withDelay } = useAnimation();
  const {
    modpacksData,
    modpackStates,
    isLoading,
    error,
    refreshData
  } = useLauncher();

  const [selectedModpack, setSelectedModpack] = useState<Modpack | null>(null);
  const [selectedModpackDetails, setSelectedModpackDetails] = useState<Modpack | null>(null);
  const [detailsLoading, setDetailsLoading] = useState(false);
  const [searchTerm, setSearchTerm] = useState('');
  const [filters, setFilters] = useState<ExploreFilterState>(EMPTY_EXPLORE_FILTERS);
  // The list unmounts while a modpack is open: remember where the user was so Back lands there
  const listScrollRef = useRef<HTMLDivElement>(null);
  const savedListScroll = useRef(0);

  const [isRefreshAnimating, setIsRefreshAnimating] = useState(false);
  const [showingDetails, setShowingDetails] = useState(false);
  const [isTransitioning, setIsTransitioning] = useState(false);

  // Handle initial modpack selection from navigation
  React.useEffect(() => {
    if (initialModpackId && modpacksData) {
      const isAlreadySelected = selectedModpack?.id === initialModpackId;
      if (isAlreadySelected) return;

      const modpack = modpacksData.modpacks.find(m => m.id === initialModpackId);
      if (modpack) {
        handleModpackSelect(modpack, true);
      }
    } else if (!initialModpackId && selectedModpack) {
      // Clear local selection if the prop becomes null (from onNavigate)
      setSelectedModpack(null);
      setShowingDetails(false);
    }
  }, [initialModpackId, modpacksData]);

  // Check if any modpack is currently installing/updating
  const hasActiveInstallation = Object.values(modpackStates).some(state =>
    ['installing', 'updating', 'launching'].includes(state.status)
  );

  const filteredModpacks = modpacksData?.modpacks.filter(modpack =>
    modpack.name.toLowerCase().includes(searchTerm.toLowerCase()) && modpackMatchesFilters(modpack, filters)
  ) || [];

  useLayoutEffect(() => {
    if (!selectedModpack && listScrollRef.current) {
      listScrollRef.current.scrollTop = savedListScroll.current;
    }
  }, [selectedModpack]);

  const latestDetailsRequest = useRef<string | null>(null);

  const handleModpackSelect = (modpack: Modpack, skipAnimation = false) => {
    if (listScrollRef.current) savedListScroll.current = listScrollRef.current.scrollTop;
    // Notify parent to sync state (important for consistent "Back" behavior)
    if (onNavigate) {
      onNavigate('explore', modpack.id);
    }

    const loadDetails = async () => {
      // Not awaited by callers, so a slow answer for a previous modpack must not win
      latestDetailsRequest.current = modpack.id;
      const isCurrent = () => latestDetailsRequest.current === modpack.id;
      setDetailsLoading(true);
      try {
        const launcherService = LauncherService.getInstance();
        const details = await launcherService.fetchModpackDetails(modpack.id);
        if (isCurrent()) setSelectedModpackDetails(details);
      } catch {
        if (isCurrent()) setSelectedModpackDetails(null);
      } finally {
        if (isCurrent()) setDetailsLoading(false);
      }
    };

    if (skipAnimation) {
      setSelectedModpack(modpack);
      setShowingDetails(true);
      loadDetails();
      return;
    }

    setIsTransitioning(true);
    withDelay(async () => {
      setSelectedModpack(modpack);
      setShowingDetails(true);
      // Not awaited: the page opens with the catalog data and fills in the details
      loadDetails();
      withDelay(() => {
        setIsTransitioning(false);
      }, 50);
    }, 50);
  };

  const selectModpackById = useStableCallback((modpackId: string) => {
    const modpack = modpacksData?.modpacks.find(m => m.id === modpackId);
    if (modpack) handleModpackSelect(modpack);
  });
  const goToMyModpacks = useStableCallback(() => onNavigate?.('my-modpacks'));

  const handleBackToList = () => {
    // 1. Clear local state with transition for instant feedback
    setIsTransitioning(true);
    setShowingDetails(false);

    withDelay(() => {
      setSelectedModpack(null);
      setIsTransitioning(false);

      // 2. Notify parent so it can clear its own state (initialModpackId prop)
      // This ensures that subsequent entries work correctly
      if (onNavigate) {
        onNavigate('explore');
      }
    }, 50);
  };

  // The catalog changed while a modpack is open: show its new data, or leave if it is gone
  const shownCatalog = useRef(modpacksData);
  React.useEffect(() => {
    if (shownCatalog.current === modpacksData) return;
    shownCatalog.current = modpacksData;
    if (!selectedModpack || !modpacksData?.modpacks.length) return;
    const fresh = modpacksData.modpacks.find(m => m.id === selectedModpack.id);
    if (!fresh) {
      handleBackToList();
      return;
    }
    setSelectedModpack(fresh);
    const id = fresh.id;
    latestDetailsRequest.current = id;
    LauncherService.getInstance().fetchModpackDetails(id)
      .then(details => {
        if (details && latestDetailsRequest.current === id) setSelectedModpackDetails(details);
      })
      .catch(() => { /* keep what is on screen */ })
      .finally(() => {
        if (latestDetailsRequest.current === id) setDetailsLoading(false);
      });
  }, [modpacksData]);

  const handleRefresh = async () => {
    setIsRefreshAnimating(true);
    try {
      await refreshData();
    } finally {
      withDelay(() => {
        setIsRefreshAnimating(false);
      }, 100);
    }
  };

  // Show overlay loader when loading initial data
  const showLoadingOverlay = isLoading && !modpacksData;

  if (error) {
    return (
      <div className="h-full flex items-center justify-center p-6">
        <ErrorMessage
          variant="panel"
          title={t('modpacks.errorLoading')}
          message={t('modpacks.checkConnection')}
          details={error}
          onRetry={refreshData}
        />
      </div>
    );
  }

  if (selectedModpack) {
    const modpackState = modpackStates[selectedModpack.id] || {
      installed: false,
      downloading: false,
      progress: { percentage: 0 },
      status: 'not_installed' as const
    };
    return (
      <div className={`h-full w-full ${getAnimationClass('transition-opacity duration-75 ease-out', '')
        } ${showingDetails && !isTransitioning
          ? 'opacity-100'
          : 'opacity-0'
        }`}
        style={getAnimationStyle({})}
      >
        <ModpackDetailsRefactored
          modpack={selectedModpackDetails || selectedModpack}
          state={modpackState}
          onBack={handleBackToList}
          isReadOnly={true}
          onNavigate={onNavigate}
          isLoadingDetails={detailsLoading}
        />
      </div>
    );
  }

  return (
    <div className={`h-full flex flex-col ${getAnimationClass('transition-opacity duration-75 ease-out', '')
      } ${isTransitioning
        ? 'opacity-0'
        : 'opacity-100'
      }`}
      style={getAnimationStyle({})}
    >
      {/* Header */}
      <div
        className="p-6 border-b border-line"
        style={{
          animation: 'fadeInUp 0.15s ease-out',
          ...getAnimationStyle({})
        }}
      >
        <div className="flex flex-col sm:flex-row justify-between items-start sm:items-center gap-4">
          <div>
            <h1 className="page-title">
              {t('navigation.explore')}
            </h1>
            <p className="page-subtitle mt-1">
              {t('navigation.exploreDesc')}
            </p>
          </div>

          <div
            className="flex items-center space-x-3"
            style={{
              animation: 'fadeInRight 0.15s ease-out 0.05s backwards',
              ...getAnimationStyle({})
            }}
          >
            <div className="relative group">
              <Search aria-hidden="true" className={`w-4 h-4 absolute left-3 top-1/2 transform -translate-y-1/2 text-fg-muted transition-colors duration-200 ${getAnimationClass('', 'group-focus-within:text-lumina-400')
                }`} />
              <input
                type="text"
                placeholder={t('modpacks.searchPlaceholder')}
                aria-label={t('modpacks.searchPlaceholder')}
                value={searchTerm}
                onChange={(e) => setSearchTerm(e.target.value)}
                className={`input-field pl-10 w-64 transition-all duration-75 ${getAnimationClass('', 'focus:ring-2 focus:ring-lumina-400/50 focus:border-lumina-400')
                  }`}
                style={getAnimationStyle({})}
              />
            </div>

            <IconButton
              label={hasActiveInstallation ? t('modpacks.refreshDisabledDuringInstall') : t('modpacks.refresh')}
              icon={RefreshCw}
              variant="secondary"
              onClick={handleRefresh}
              disabled={isLoading || hasActiveInstallation}
              aria-busy={isLoading || isRefreshAnimating || undefined}
              className={isLoading || isRefreshAnimating ? '[&>svg]:animate-spin' : ''}
            />
          </div>
        </div>
      </div>

      {/* Content */}
      <div ref={listScrollRef} className="flex-1 overflow-auto">
        {showLoadingOverlay ? (
          /* Skeleton loading state - inline, not blocking */
          <div className="p-6 space-y-8">
            {[1, 2, 3].map((section) => (
              <div key={section} className="space-y-4">
                {/* Section header skeleton */}
                <div className="flex items-center space-x-2 border-b border-line pb-2 animate-pulse">
                  <div className="h-6 w-32 bg-surface-raised rounded" />
                  <div className="h-5 w-8 bg-surface-raised rounded-full" />
                </div>
                {/* Grid skeleton */}
                <div className="grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-6">
                  {[1, 2, 3].map((card) => (
                    <div key={card} className="bg-surface rounded-lg shadow-md overflow-hidden animate-pulse">
                      <div className="h-48 bg-surface-raised" />
                      <div className="p-4">
                        <div className="h-5 bg-surface-raised rounded w-3/4 mb-2" />
                        <div className="h-4 bg-surface-raised rounded w-1/2 mb-3" />
                        <div className="h-10 bg-surface-raised rounded-lg" />
                      </div>
                    </div>
                  ))}
                </div>
              </div>
            ))}
          </div>
        ) : (
          <div className="p-6 xl:flex xl:items-start xl:gap-8">
            <ExploreFilters modpacks={modpacksData?.modpacks ?? []} filters={filters} onChange={setFilters} />
            <div className="min-w-0 flex-1">
        {filteredModpacks.length === 0 ? (
          <div className="flex items-center justify-center py-16">
            <div className="empty-state">
              <div className="w-16 h-16 bg-surface-raised rounded-lg flex items-center justify-center mx-auto mb-4">
                <Search className="w-8 h-8 text-fg-muted" aria-hidden="true" />
              </div>
              <h2 className="text-fg text-xl font-semibold mb-2">
                {searchTerm ? t('modpacks.noResults') : t('modpacks.noModpacks')}
              </h2>
              <p className="text-fg-secondary">
                {searchTerm
                  ? t('modpacks.tryDifferentSearch')
                  : t('modpacks.checkConnection')
                }
              </p>
              {(searchTerm || filters !== EMPTY_EXPLORE_FILTERS) && (
                <Button type="button" className="mt-4" onClick={() => { setSearchTerm(''); setFilters(EMPTY_EXPLORE_FILTERS); }}>
                  {t('modpacks.clearSearch')}
                </Button>
              )}
            </div>
          </div>
        ) : (
          <div className="space-y-8">
            {/* Helper function to render a category section */}
            {(['official', 'partner', 'community'] as const).map((category) => {
              const categoryModpacks = filteredModpacks.filter(m => {
                // Default to community if no category is set, or match the category
                if (!m.category) return category === 'community';
                return m.category === category;
              });

              if (categoryModpacks.length === 0) return null;

              return (
                <div key={category} className="space-y-4">
                  <div className="flex items-center space-x-2 border-b border-line pb-2">
                    <h2 className="text-xl font-bold text-fg">
                      {t(`modpacks.category.${category}`)}
                    </h2>
                    <span className="badge badge-neutral rounded-full">
                      {categoryModpacks.length}
                    </span>
                  </div>

                  <div className="grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-6">
                    {categoryModpacks.map((modpack, index) => {
                      const modpackState = modpackStates[modpack.id] || NOT_INSTALLED_STATE;

                      return (
                        <div
                          key={modpack.id}
                          style={{
                            animation: `fadeInUp 0.15s ease-out ${index * 0.02 + 0.1}s backwards`,
                            ...getAnimationStyle({})
                          }}
                        >
                          <ModpackCard
                            modpack={modpack}
                            state={modpackState}
                            onSelect={selectModpackById}
                            index={index}
                            isReadOnly={true}
                            onNavigateToMyModpacks={goToMyModpacks}
                          />
                        </div>
                      );
                    })}
                  </div>
                </div>
              );
            })}
          </div>
        )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};

export default ModpacksPage; 