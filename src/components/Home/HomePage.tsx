import { useState, useEffect, useMemo } from 'react';
import { useTranslation } from 'react-i18next';
import { ArrowRight, Clock, Play } from 'lucide-react';
import { invoke } from '@tauri-apps/api/core';
import ModpackCard from '../Modpacks/ModpackCard';
import { Modpack } from '../../types/launcher';
import LauncherService from '../../services/launcherService';
import { useLauncher } from '../../contexts/LauncherContext';
import { useStableCallback } from '../../hooks/useStableCallback';

// Shared by every card without a state yet: a new object per render would defeat ModpackCard's memo
const NOT_INSTALLED_STATE = {
  installed: false,
  downloading: false,
  progress: { percentage: 0 },
  status: 'not_installed' as const
};

interface HomePageProps {
  onNavigate?: (_section: string, _modpackId?: string) => void;
}

export function HomePage({ onNavigate }: HomePageProps) {
  const { t } = useTranslation();
  const { modpackStates, userSettings } = useLauncher();
  const [comingSoonModpacks, setComingSoonModpacks] = useState<Modpack[]>([]);
  const [featuredModpacks, setFeaturedModpacks] = useState<Modpack[]>([]);
  const [discoverModpacks, setDiscoverModpacks] = useState<Modpack[]>([]);
  const [localModpacksMap, setLocalModpacksMap] = useState<Map<string, Modpack>>(new Map());
  const [_loading, setLoading] = useState(true);

  const openInMyModpacks = useStableCallback((modpackId: string) => onNavigate?.('my-modpacks', modpackId));
  const openInExplore = useStableCallback((modpackId: string) => onNavigate?.('explore', modpackId));
  const goToMyModpacks = useStableCallback(() => onNavigate?.('my-modpacks'));

  const displayName = useMemo(() => {
    // 1. Try Discord Global Name (LuminaKraft Profile)
    if (userSettings.discordAccount?.globalName) {
      return userSettings.discordAccount.globalName;
    }
    // 2. Try Discord Username
    if (userSettings.discordAccount?.username) {
      return userSettings.discordAccount.username;
    }
    // 3. Try Microsoft Username
    if (userSettings.microsoftAccount?.username) {
      return userSettings.microsoftAccount.username;
    }
    // 4. Fallback to offline username
    return userSettings.username || 'Player';
  }, [userSettings]);

  useEffect(() => {
    loadHomePageData();
  }, []);

  // Load local modpack metadata when installed modpacks change
  useEffect(() => {
    const loadLocalModpacks = async () => {
      const installedIds = Object.entries(modpackStates)
        .filter(([_, state]) => state.installed)
        .map(([id]) => id);

      const newMap = new Map<string, Modpack>();

      for (const id of installedIds) {
        // Skip if already in server modpacks
        if ([...featuredModpacks, ...comingSoonModpacks, ...discoverModpacks].some(m => m.id === id)) {
          continue;
        }

        try {
          // Get cached modpack data (name, logo, etc.)
          const cachedData = await invoke<string | null>('get_cached_modpack_data', {
            modpackId: id
          });

          // Get instance metadata (minecraft version, modloader, etc.)
          const instanceMetadata = await invoke<string | null>('get_instance_metadata', {
            modpackId: id
          });

          let modpack: Modpack = {
            id,
            name: 'Local Modpack',
            description: '',
            version: '',
            minecraftVersion: '',
            modloader: '',
            modloaderVersion: '',
            isActive: true, // Local modpacks are always active
            isComingSoon: false,
            isNew: false,
            logo: '',
            backgroundImage: '',
          } as Modpack;

          // Merge cached data if available
          if (cachedData) {
            const cached = JSON.parse(cachedData);
            modpack = { ...modpack, ...cached, isActive: true };
          }

          // Merge instance metadata if available
          if (instanceMetadata) {
            const instance = JSON.parse(instanceMetadata);
            modpack = {
              ...modpack,
              name: instance.name || modpack.name,
              version: instance.version || modpack.version,
              minecraftVersion: instance.minecraftVersion || modpack.minecraftVersion,
              modloader: instance.modloader || modpack.modloader,
              modloaderVersion: instance.modloaderVersion || modpack.modloaderVersion,
            };
          }

          newMap.set(id, modpack);
        } catch (error) {
          console.error(`Failed to load local modpack ${id}:`, error);
        }
      }

      setLocalModpacksMap(newMap);
    };

    loadLocalModpacks();
  }, [modpackStates, featuredModpacks, comingSoonModpacks, discoverModpacks]);

  const loadHomePageData = async () => {
    setLoading(true);
    try {
      const service = LauncherService.getInstance();
      const data = await service.fetchModpacksData();
      const allModpacks = data.modpacks;

      if (allModpacks && allModpacks.length > 0) {
        // Filter Coming Soon modpacks (active + coming soon)
        const comingSoon = allModpacks.filter(
          modpack => modpack.isActive && modpack.isComingSoon
        );
        setComingSoonModpacks(comingSoon);

        // Filter Featured modpacks (active + NOT coming soon + (official OR partner OR new))
        const featured = allModpacks
          .filter(
            modpack => modpack.isActive && !modpack.isComingSoon &&
              (modpack.category === 'official' || modpack.category === 'partner' || modpack.isNew)
          )
          .sort((a, b) => (b.downloads || 0) - (a.downloads || 0)); // Sort by downloads descending

        setFeaturedModpacks(featured);

        // Get random modpacks for discover section (active + NOT coming soon + NOT in featured)
        const availableForDiscover = allModpacks.filter(
          modpack => modpack.isActive && !modpack.isComingSoon &&
            !featured.some(f => f.id === modpack.id)
        );

        // Shuffle and take 4
        const shuffled = [...availableForDiscover].sort(() => Math.random() - 0.5);
        setDiscoverModpacks(shuffled.slice(0, 4));
      }
    } catch (error) {
      console.error('Error loading homepage data:', error);
    } finally {
      setLoading(false);
    }
  };

  // Build a map of all available modpacks (server + local)
  const allModpacksMap = useMemo(() => {
    const map = new Map<string, Modpack>();

    // Add server modpacks
    [...featuredModpacks, ...comingSoonModpacks, ...discoverModpacks].forEach(m => {
      map.set(m.id, m);
    });

    // Add local modpacks
    localModpacksMap.forEach((modpack, id) => {
      if (!map.has(id)) {
        map.set(id, modpack);
      }
    });

    return map;
  }, [featuredModpacks, comingSoonModpacks, discoverModpacks, localModpacksMap]);

  // Get recently played instances
  const recentInstances = useMemo(() => {
    const installed = Object.entries(modpackStates)
      .filter(([_, state]) => state.installed)
      .map(([id]) => id)
      .slice(0, 3); // Get top 3

    return installed;
  }, [modpackStates]);

  // No longer blocking the whole page with a spinner. 
  // We want to show "Jump back in" immediately if local modpacks are available.

  return (
    <div className="page space-y-8">
      {/* Minimal Hero Section - More professional */}
      <div className="mb-2">
        <h1 className="page-title mb-1">
          {t('home.hero.title')} <span className="text-accent">{displayName}</span>
        </h1>
      </div>

      {/* Wide window: sections on the left, "coming soon" as a side column */}
      <div className={`grid gap-8 ${comingSoonModpacks.length > 0 ? 'xl:grid-cols-[minmax(0,1fr)_24rem]' : ''}`}>

      {/* Jump back in Section */}
      {recentInstances.length > 0 && (
        <section className="xl:col-start-1">
          <div className="flex items-center justify-between mb-4">
            <h2 className="text-xl font-bold text-fg flex items-center gap-2">
              <Play className="w-5 h-5" />
              {t('home.jumpBackIn.title')}
            </h2>
          </div>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-6">
            {recentInstances.map((modpackId, index) => {
              const modpack = allModpacksMap.get(modpackId);

              if (!modpack) return null;

              const state = modpackStates[modpack.id] || NOT_INSTALLED_STATE;

              return (
                <ModpackCard
                  key={modpack.id}
                  modpack={modpack}
                  state={state}
                  onSelect={openInMyModpacks}
                  index={index}
                  isReadOnly={false}
                  onNavigateToMyModpacks={goToMyModpacks}
                />
              );
            })}
          </div>
        </section>
      )}

      {/* Coming Soon Section */}
      {comingSoonModpacks.length > 0 && (
        <section className="xl:col-start-2 xl:row-start-1 xl:row-span-3">
          <div className="flex items-center justify-between mb-4">
            <h2 className="text-xl font-bold text-fg flex items-center gap-2">
              <Clock className="w-5 h-5" />
              {t('home.comingSoon.title')}
            </h2>
          </div>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-6">
            {comingSoonModpacks.slice(0, 4).map((modpack, index) => {
              const state = modpackStates[modpack.id] || NOT_INSTALLED_STATE;
              return (
                <ModpackCard
                  key={modpack.id}
                  modpack={modpack}
                  state={state}
                  onSelect={openInExplore}
                  index={index}
                  isReadOnly={true}
                  onNavigateToMyModpacks={goToMyModpacks}
                />
              );
            })}
          </div>
        </section>
      )}

      {/* Featured Section */}
      <section className="xl:col-start-1">
        <div className="flex items-center justify-between mb-4">
          <h2 className="text-xl font-bold text-fg">
            {t('home.featured.title')}
          </h2>
          <button
            onClick={() => onNavigate?.('explore')}
            type="button"
            className="flex items-center gap-2 text-accent hover:underline font-medium group transition-colors duration-150"
          >
            {t('home.viewAll')}
            <ArrowRight aria-hidden="true" className="w-4 h-4 transition-transform duration-150 group-hover:translate-x-1" />
          </button>
        </div>
        {featuredModpacks.length > 0 ? (
          <div className="grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-6">
            {featuredModpacks.slice(0, 6).map((modpack, index) => {
              const state = modpackStates[modpack.id] || NOT_INSTALLED_STATE;
              return (
                <ModpackCard
                  key={modpack.id}
                  modpack={modpack}
                  state={state}
                  onSelect={openInExplore}
                  index={index}
                  isReadOnly={true}
                  onNavigateToMyModpacks={goToMyModpacks}
                />
              );
            })}
          </div>
        ) : (
          <div className="card empty-state">
            <p>
              {t('home.featured.empty')}
            </p>
          </div>
        )}
      </section>

      {/* Discover Section */}
      {discoverModpacks.length > 0 && (
        <section className="xl:col-start-1">
          <div className="flex items-center justify-between mb-4">
            <h2 className="text-xl font-bold text-fg">
              {t('home.discover.title')}
            </h2>
            <button
              onClick={() => onNavigate?.('explore')}
              type="button"
            className="flex items-center gap-2 text-accent hover:underline font-medium group transition-colors duration-150"
            >
              {t('home.discover.viewAll')}
              <ArrowRight aria-hidden="true" className="w-4 h-4 transition-transform duration-150 group-hover:translate-x-1" />
            </button>
          </div>
          <div className="grid grid-cols-[repeat(auto-fill,minmax(20rem,1fr))] gap-6">
            {discoverModpacks.map((modpack, index) => {
              const state = modpackStates[modpack.id] || NOT_INSTALLED_STATE;
              return (
                <ModpackCard
                  key={modpack.id}
                  modpack={modpack}
                  state={state}
                  onSelect={openInExplore}
                  index={index}
                  isReadOnly={true}
                  onNavigateToMyModpacks={goToMyModpacks}
                />
              );
            })}
          </div>
        </section>
      )}
      </div>
    </div>
  );
}

export default HomePage;
