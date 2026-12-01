import { invoke } from '@tauri-apps/api/core';
import axios from 'axios';
import { supabase } from './supabaseClient';
import i18next from 'i18next';
import AuthService from './authService';
import JSZip from 'jszip';
import { listen } from '@tauri-apps/api/event';
import type {
  ModpacksData,
  InstanceMetadata,
  UserSettings,
  ModpackStatus,
  ProgressInfo,
  MicrosoftAccount
} from '../types/launcher';



import { readFile } from '@tauri-apps/plugin-fs';
import { open } from '@tauri-apps/plugin-dialog';
import { IntegrityError } from './IntegrityError';
import toast from 'react-hot-toast';
import { automaticRamMb, ramExceedsSystem } from '../utils/ram';
import { concurrencySetting, MAX_CONCURRENT_DOWNLOADS, MAX_CONCURRENT_WRITES } from '../utils/concurrency';
import { importedModpackId, importedModpackName } from '../utils/importedModpack';

/**
 * Cache TTL constants in milliseconds
 */
const CACHE_TTL = {
  MODPACKS: 5 * 60 * 1000, // 5 minutes (reduced from 30)
  FEATURED: 5 * 60 * 1000, // 5 minutes
  CATEGORIES: 24 * 60 * 60 * 1000, // 24 hours
  SEARCH: 2 * 60 * 1000, // 2 minutes
  MODPACK_DETAILS: 10 * 60 * 1000, // 10 minutes
  PARTNERS: 10 * 60 * 1000 // 10 minutes
} as const;

interface CacheEntry<T = any> {
  data: T;
  timestamp: number;
  expiresAt: number;  // TTL-based expiry
}

/** Name of the OS credential store entry holding the Microsoft account tokens */
const SECURE_MICROSOFT_KEY = 'microsoft_account';
/** Marks a saved Microsoft account whose tokens live in the credential store */
const SECURE_TOKENS_FLAG = 'tokensInSecureStore';

// Helper function to check if we're running in Tauri context
function isTauriContext(): boolean {
  return typeof window !== 'undefined' &&
    (window as any).__TAURI_INTERNALS__ !== undefined;
}

// Helper function to safely invoke Tauri commands
async function safeInvoke<T>(command: string, payload?: any): Promise<T> {
  if (!isTauriContext()) {
    throw new Error('Tauri context not available. Please run the application with Tauri.');
  }
  return invoke<T>(command, payload);
}

class LauncherService {
  private static instance: LauncherService;
  private modpacksData: ModpacksData | null = null;
  private userSettings: UserSettings;
  private cache: Map<string, CacheEntry> = new Map();
  private readonly cacheTTL = 5 * 60 * 1000; // 5 minutes for all modpack data (synced with periodic refresh interval)
  private readonly requestTimeout = 30000; // 30 seconds
  // True on the very first start (no saved settings): RAM gets sized to this PC
  private isFirstRun = false;
  // null = not tried yet; false = no credential store here (e.g. Linux without a secret service) or it failed
  private secureStoreAvailable: boolean | null = null;

  constructor() {
    this.userSettings = this.loadUserSettings();
    this.setupAxiosDefaults();
    // Remove legacy launcherDataUrl from localStorage if present
    if (typeof window !== 'undefined' && window.localStorage) {
      const saved = localStorage.getItem('LuminaKraftLauncher_settings');
      if (saved) {
        try {
          const parsed = JSON.parse(saved);
          if ('launcherDataUrl' in parsed) {
            delete parsed.launcherDataUrl; // removed, endpoint is hardcoded
            localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify(parsed));
          }
        } catch {
          // Ignore JSON parsing errors for legacy settings
        }
      }
    }
  }

  static getInstance(): LauncherService {
    if (!LauncherService.instance) {
      LauncherService.instance = new LauncherService();
    }
    return LauncherService.instance;
  }

  private setupAxiosDefaults(): void {
    axios.defaults.timeout = this.requestTimeout;
  }

  private detectDefaultLanguage(): string {
    try {
      // Check if user has manually set a language preference
      const storedLanguage = localStorage.getItem('LuminaKraftLauncher-language');
      if (storedLanguage && ['es', 'en'].includes(storedLanguage)) {
        return storedLanguage;
      }

      // Detect browser language - same logic as i18n
      const browserLanguage = navigator.language || (navigator as any).languages?.[0];
      if (browserLanguage) {
        // If any Spanish variant (es, es-ES, es-MX, es-AR, etc.), use Spanish
        if (browserLanguage.toLowerCase().startsWith('es')) {
          return 'es';
        }
      }
    } catch (error) {
      console.error('Error detecting default language:', error);
    }

    // Default to English for all other languages or on error
    return 'en';
  }

  private loadUserSettings(): UserSettings {
    const defaultSettings: UserSettings = {
      username: 'Player',
      allocatedRam: 4096, // Default 4GB in MB
      language: this.detectDefaultLanguage(),
      authMethod: 'offline',
      clientToken: this.generateClientToken() // Generate immediately, not undefined
    };

    try {
      const saved = localStorage.getItem('LuminaKraftLauncher_settings');
      if (saved) {
        const parsed = JSON.parse(saved);
        const merged = { ...defaultSettings, ...parsed } as UserSettings;

        // CRITICAL: Always ensure we have a client token for offline auth
        if (!merged.clientToken) {
          console.warn('⚠️ ClientToken missing in saved settings, generating new one');
          merged.clientToken = this.generateClientToken();
        }

        // RAM Migration: Convert old GB values to MB
        // Old versions stored RAM in GB (e.g., 4, 6.5, 8)
        // New versions store in MB (e.g., 4096, 6656, 8192)
        // Detection: If value < 128, it's likely in GB (no one allocates less than 128 MB)
        // Also handle decimal values which would fail u32 conversion in backend
        if (merged.allocatedRam < 128 || !Number.isInteger(merged.allocatedRam)) {
          const oldValue = merged.allocatedRam;
          // Convert GB to MB and round to nearest integer
          merged.allocatedRam = Math.round(oldValue * 1024);
          console.log(`🔄 RAM Migration: ${oldValue} GB → ${merged.allocatedRam} MB`);
        }

        // Save the merged settings with guaranteed clientToken and migrated RAM
        try {
          localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify(merged));
        } catch (saveError) {
          console.error('Error saving merged settings to localStorage:', saveError);
        }

        return merged;
      }
    } catch (error) {
      console.error('Error loading user settings:', error);
    }

    // Fallback: return default settings (which already have a clientToken generated)
    this.isFirstRun = true;
    try {
      localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify(defaultSettings));
    } catch (saveError) {
      console.error('Error saving default settings to localStorage:', saveError);
    }

    console.log('✅ Using default settings with generated clientToken');
    return defaultSettings;
  }

  /**
   * First start only: size the default RAM to this PC (half its memory, 2-8 GB)
   * instead of a fixed 4 GB. A value the player already chose is never touched.
   */
  async applyAutomaticRamDefault(): Promise<void> {
    if (!this.isFirstRun || !isTauriContext()) return;
    this.isFirstRun = false;
    try {
      const systemBytes = await safeInvoke<number>('get_system_memory');
      const ram = automaticRamMb(systemBytes);
      this.saveUserSettings({ allocatedRam: ram });
      console.log(`🧠 Default RAM set to ${ram} MB for this PC`);
    } catch (error) {
      console.warn('Could not read system memory, keeping default RAM:', error);
    }
  }

  /**
   * Checks before installing/updating (disk space, Java not quarantined, download
   * servers reachable). Returns the problems found; empty when everything is fine
   * or when the check itself can't run.
   */
  async runPreflight(downloadUrls: string[]): Promise<{ code: string; detail: string }[]> {
    if (!isTauriContext()) return [];
    try {
      return await safeInvoke<{ code: string; detail: string }[]>('preflight_check', {
        downloadUrls: downloadUrls.filter(url => /^https?:\/\//i.test(url)),
      });
    } catch (error) {
      console.warn('Preflight check could not run, continuing:', error);
      return [];
    }
  }

  saveUserSettings(settings: Partial<UserSettings>): void {
    this.userSettings = { ...this.userSettings, ...settings };
    this.persistSettings(this.userSettings);
  }

  /**
   * Write settings to localStorage, keeping the Microsoft tokens out of it: they go to
   * the OS credential store (Windows Credential Manager / macOS Keychain), because
   * localStorage is a plain-text file any program can read. Where there is no
   * credential store (e.g. Linux without a secret service) or it fails, the tokens stay in localStorage as before.
   */
  private persistSettings(settings: UserSettings): void {
    const account = settings.microsoftAccount;
    const canUseSecureStore = isTauriContext() && this.secureStoreAvailable !== false;

    if (account && canUseSecureStore && (account.accessToken || account.refreshToken)) {
      const withoutTokens = {
        ...settings,
        microsoftAccount: { ...account, accessToken: '', refreshToken: '', [SECURE_TOKENS_FLAG]: true },
      };
      localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify(withoutTokens));
      safeInvoke('secure_store_set', { key: SECURE_MICROSOFT_KEY, value: JSON.stringify(account) })
        .catch(error => {
          console.warn('Credential store unavailable, keeping Microsoft tokens in localStorage:', error);
          this.secureStoreAvailable = false;
          localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify(settings));
        });
      return;
    }

    localStorage.setItem('LuminaKraftLauncher_settings', JSON.stringify(settings));
    if (!account && canUseSecureStore) {
      // Signed out of Microsoft: remove the stored tokens too
      safeInvoke('secure_store_delete', { key: SECURE_MICROSOFT_KEY }).catch(() => { /* nothing stored */ });
    }
  }

  /**
   * On start: bring the Microsoft tokens back from the credential store, and move
   * tokens saved in localStorage by older versions into it.
   */
  async loadSecureSettings(): Promise<void> {
    const account = this.userSettings.microsoftAccount as (MicrosoftAccount & { [SECURE_TOKENS_FLAG]?: boolean }) | undefined;
    if (!account || !isTauriContext()) return;

    if (!account[SECURE_TOKENS_FLAG]) {
      // Older version: tokens are still in localStorage, move them
      if (account.accessToken || account.refreshToken) this.persistSettings(this.userSettings);
      return;
    }

    try {
      const stored = await safeInvoke<string | null>('secure_store_get', { key: SECURE_MICROSOFT_KEY });
      if (stored) {
        const tokens = JSON.parse(stored) as MicrosoftAccount;
        this.userSettings = {
          ...this.userSettings,
          microsoftAccount: { ...account, accessToken: tokens.accessToken, refreshToken: tokens.refreshToken },
        };
        delete (this.userSettings.microsoftAccount as { [SECURE_TOKENS_FLAG]?: boolean })[SECURE_TOKENS_FLAG];
      } else {
        // Credential removed by hand: the player has to sign in with Microsoft again
        console.warn('Microsoft tokens not found in the credential store');
      }
    } catch (error) {
      console.error('Could not read Microsoft tokens from the credential store:', error);
    }
  }

  getUserSettings(): UserSettings {
    return { ...this.userSettings };
  }

  /**
   * Check if backend connection is healthy
   */
  async checkAPIHealth(): Promise<boolean> {
    try {
      // Test backend connection by making a simple query
      const { error } = await supabase
        .from('modpacks')
        .select('id')
        .limit(1);

      if (error) {
        console.error('Backend health check failed:', error);
        return false;
      }

      return true;
    } catch (error) {
      console.error('Backend health check failed:', error);
      return false;
    }
  }

  private getFallbackData(): ModpacksData {
    return {
      modpacks: []
    };
  }

  /**
   * Fetches the lightweight modpacks data for browsing from Supabase
   * Uses the modpacks_i18n() function for automatic translation
   * Caches under 'modpacks_data' for clarity.
   */
  async fetchModpacksData(): Promise<ModpacksData> {
    try {
      const lang = this.userSettings.language || 'en';
      const cacheKey = `modpacks_data_${lang}`;
      const cached = this.cache.get(cacheKey);
      const persisted = this.readPersistentCache<ModpacksData>(cacheKey);
      if (cached && Date.now() - cached.timestamp < this.cacheTTL) {
        this.modpacksData = cached.data;
        return cached.data;
      }
      if (persisted && Date.now() - persisted.timestamp < this.cacheTTL) {
        this.modpacksData = persisted.data;
        this.cache.set(cacheKey, { data: persisted.data, timestamp: persisted.timestamp, expiresAt: persisted.timestamp + CACHE_TTL.MODPACKS });
        return persisted.data;
      }
      console.log('Fetching modpacks data from Supabase...');

      // Fetch partners first to map names
      const partners = await this.fetchPartners();
      const partnersMap = new Map(partners.map((p: any) => [p.id, p.name]));

      // Fetch modpack partner associations directly (workaround for potential RPC missing field)
      const { data: modpackPartners } = await supabase
        .from('modpacks')
        .select('id, partner_id');

      const modpackPartnerMap = new Map(modpackPartners?.map((m: any) => [m.id, m.partner_id]) || []);

      // Fetch modpacks using the i18n function
      const result = await supabase.rpc('modpacks_i18n', {
        p_language: lang
      } as any);
      const { data, error } = result as { data: any[] | null; error: any };

      if (error) {
        console.error('Error fetching modpacks from Supabase:', error);
        throw error;
      }

      // Transform Supabase data to match launcher format
      if (data && data.length > 0) {
        console.log('📦 Raw modpack data sample:', data[0]);
        console.log(`📦 Total modpacks returned by RPC: ${data.length}`);
        data.forEach((m: any) => {
          console.log(`  - ${m.name} (active: ${m.is_active}, coming_soon: ${m.is_coming_soon}, upload_status: ${m.upload_status})`);
        });
      } else {
        console.log('⚠️ No modpacks returned by modpacks_i18n RPC');
      }

      // Fetch stats for all modpacks in parallel
      const statsMap = new Map<string, any>();
      if (data && data.length > 0) {
        console.log(`🔄 Fetching stats for ${data.length} modpacks...`);
        const statsPromises: Promise<null>[] = data.map((modpack: any) => {
          console.log(`  Requesting stats for: ${modpack.name} (${modpack.id})`);
          return (supabase.rpc('get_modpack_aggregate_stats', { p_modpack_id: modpack.id } as any) as unknown as Promise<any>)
            .then((result: any) => {
              console.log(`📊 Stats response for ${modpack.name}:`, { data: result.data, error: result.error });
              if (result.data) {
                // RPC returns array, get first element
                const stats = Array.isArray(result.data) ? result.data[0] : result.data;
                statsMap.set(modpack.id, stats);
                console.log(`✅ Stats stored for ${modpack.name}:`, stats);
              } else if (result.error) {
                console.warn(`⚠️ Stats error for ${modpack.name}:`, result.error);
              }
              return null;
            })
            .catch((error: any) => {
              console.error(`❌ Failed to fetch stats for modpack ${modpack.id}:`, error);
              return null;
            })
        });
        console.log(`⏳ Waiting for ${statsPromises.length} stat requests...`);
        await Promise.all(statsPromises);
        console.log(`✨ Stats fetch complete. Stored ${statsMap.size} results`);
      }

      // Fetch author display names for community modpacks
      const communityAuthorIds = data?.filter((m: any) => m.category === 'community' && m.author_id)
        .map((m: any) => m.author_id) || [];
      const uniqueAuthorIds = [...new Set(communityAuthorIds)];
      const authorNameMap = new Map<string, string>();

      if (uniqueAuthorIds.length > 0) {
        try {
          // Use users_public view — public.users no longer permits anon/cross-user reads (RLS).
          const { data: authors } = await supabase
            .from('users_public' as any)
            .select('id, display_name, discord_global_name, discord_username')
            .in('id', uniqueAuthorIds);

          if (authors) {
            authors.forEach((a: any) => {
              // Priority: display_name > discord_global_name > discord_username
              const displayName = a.display_name || a.discord_global_name || a.discord_username || 'Unknown';
              authorNameMap.set(a.id, displayName);
            });
            console.log(`✅ Fetched ${authors.length} author names for community modpacks`);
          }
        } catch (error) {
          console.error('Error fetching author names:', error);
        }
      }

      // Helper function to check if modpack is new
      // Priority: 1) Check DB is_new flag (admin override), 2) Calculate based on published_at date (7 days)
      // Note: Coming soon modpacks are never marked as "New" - they get their own badge
      const isModpackNew = (dbIsNew: boolean, publishedAt: string | null, isComingSoon: boolean): boolean => {
        // Coming soon modpacks don't get the "New" badge
        if (isComingSoon) return false;

        // If admin explicitly set is_new to true in DB, honor that
        if (dbIsNew) return true;

        // Otherwise, check if published within last 7 days
        if (!publishedAt) return false;
        const publishDate = new Date(publishedAt);
        const now = new Date();
        const daysOld = (now.getTime() - publishDate.getTime()) / (1000 * 60 * 60 * 24);
        return daysOld <= 7;
      };

      const modpacks = data?.map((modpack: any) => ({
        id: modpack.id,
        slug: modpack.slug,
        category: modpack.category,
        name: modpack.name,
        shortDescription: modpack.short_description,
        description: modpack.description,
        version: modpack.version,
        minecraftVersion: modpack.minecraft_version,
        modloader: modpack.modloader,
        modloaderVersion: modpack.modloader_version,
        gamemode: modpack.gamemode,
        ip: modpack.server_ip,
        logo: modpack.logo_url,
        banner: modpack.banner_url,
        backgroundImage: modpack.banner_url, // Use banner as background
        urlModpackZip: modpack.modpack_file_url,
        primaryColor: modpack.primary_color,
        isNew: isModpackNew(modpack.is_new, modpack.published_at, modpack.is_coming_soon),
        isActive: modpack.is_active,
        isComingSoon: modpack.is_coming_soon,
        youtubeEmbed: modpack.youtube_embed,
        tiktokEmbed: modpack.tiktok_embed,
        partnerId: modpack.partner_id || modpackPartnerMap.get(modpack.id),
        partnerName: (modpack.partner_id || modpackPartnerMap.get(modpack.id)) ? partnersMap.get(modpack.partner_id || modpackPartnerMap.get(modpack.id)) : undefined,
        authorName: modpack.category === 'community' && modpack.author_id ? authorNameMap.get(modpack.author_id) : undefined,
        publishedAt: modpack.published_at,
        downloads: statsMap.get(modpack.id)?.total_downloads || 0,
        allowCustomMods: modpack.allow_custom_mods,
        allowCustomResourcepacks: modpack.allow_custom_resourcepacks,
        customProtectedPaths: modpack.custom_protected_paths,
        fileSha256: modpack.file_sha256, // SHA256 of the ZIP file
        recommendedRam: modpack.recommended_ram,
      })) || [];

      this.modpacksData = { modpacks };
      const now = Date.now();
      this.cache.set(cacheKey, {
        data: this.modpacksData,
        timestamp: now,
        expiresAt: now + CACHE_TTL.MODPACKS
      });
      this.writePersistentCache(cacheKey, this.modpacksData);
      console.log(`✅ Loaded ${modpacks.length} modpacks from Supabase`);
      return this.modpacksData;
    } catch (error) {
      console.error('Error fetching modpacks data:', error);
      const lang = this.userSettings.language || 'en';
      const cacheKey = `modpacks_data_${lang}`;
      const cached2 = this.cache.get(cacheKey);
      if (cached2) {
        console.warn('Using cached modpacks data as fallback');
        this.modpacksData = cached2.data;
        return cached2.data;
      }
      // Offline or server too slow: an old catalog is better than an empty launcher
      const stale = this.readPersistentCache<ModpacksData>(cacheKey);
      if (stale) {
        console.warn('Using expired saved modpacks data as fallback');
        this.modpacksData = stale.data;
        return stale.data;
      }
      const fallback = this.getFallbackData();
      this.modpacksData = fallback;
      return fallback;
    }
  }

  /**
   * Fetches and caches full details for a specific modpack from Supabase
   * Includes features, images, collaborators, and stats
   * @param modpackId string
   */
  async fetchModpackDetails(modpackId: string): Promise<any> {
    // Catalog ids are UUIDs; a modpack imported from a file has none, so asking
    // Supabase only logs "Error fetching modpack" every time its page opens
    if (!this.isValidUUID(modpackId)) {
      return null;
    }
    const lang = this.userSettings.language || 'en';
    const cacheKey = `modpack_details_${modpackId}_${lang}`;
    const cached = this.cache.get(cacheKey);
    const persisted = this.readPersistentCache<any>(cacheKey);
    if (cached && Date.now() - cached.timestamp < this.cacheTTL) {
      return cached.data;
    }
    if (persisted && Date.now() - persisted.timestamp < this.cacheTTL) {
      this.cache.set(cacheKey, { data: persisted.data, timestamp: persisted.timestamp, expiresAt: persisted.timestamp + CACHE_TTL.MODPACK_DETAILS });
      return persisted.data;
    }

    try {
      // Fetch modpack basic info with latest version
      // Note: We don't filter by is_active=true because coming soon modpacks may not be active yet
      const { data: modpackData, error: modpackError } = await supabase
        .from('modpacks')
        .select(`
          *,
          modpack_versions (
            version,
            minecraft_version,
            modloader_version,
            file_url,
            file_size,
            file_sha256,
            created_at
          )
        `)
        .eq('id', modpackId)
        .order('created_at', { foreignTable: 'modpack_versions', ascending: false })
        .limit(1, { foreignTable: 'modpack_versions' })
        .single() as { data: any; error: any };

      if (modpackError || !modpackData) {
        console.error('Error fetching modpack from Supabase:', modpackError);
        if (persisted) return persisted.data;
        return null;
      }

      // Extract latest version info
      const latestVersion = modpackData.modpack_versions?.[0] || null;

      // Fetch related data in parallel
      const [featuresResult, imagesResult, collaboratorsResult, statsResult] = await Promise.all([
        supabase
          .from('modpack_features')
          .select('*')
          .eq('modpack_id', modpackId)
          .order('sort_order'),
        supabase
          .from('modpack_images')
          .select('*')
          .eq('modpack_id', modpackId)
          .order('sort_order'),
        supabase
          .from('modpack_collaborators')
          .select('*')
          .eq('modpack_id', modpackId)
          .order('sort_order'),
        (async () => {
          const result = await supabase.rpc('get_modpack_aggregate_stats', { p_modpack_id: modpackId } as any);
          return result as { data: any; error: any };
        })()
      ]);

      // Helper function to get translation
      const getTranslation = (i18nField: Record<string, string> | null) => {
        if (!i18nField) return '';
        return i18nField[lang] || i18nField['en'] || '';
      };

      // Transform to launcher format
      const details = {
        id: modpackData.id,
        slug: modpackData.slug,
        category: modpackData.category,
        name: getTranslation(modpackData.name_i18n),
        shortDescription: getTranslation(modpackData.short_description_i18n),
        description: getTranslation(modpackData.description_i18n),
        version: latestVersion?.version || modpackData.version,
        minecraftVersion: latestVersion?.minecraft_version || modpackData.minecraft_version,
        modloader: modpackData.modloader,
        modloaderVersion: latestVersion?.modloader_version || modpackData.modloader_version,
        gamemode: modpackData.gamemode,
        ip: modpackData.server_ip,
        logo: modpackData.logo_url,
        banner: modpackData.banner_url,
        backgroundImage: modpackData.banner_url, // Use banner as background
        urlModpackZip: latestVersion?.file_url || null,
        primaryColor: modpackData.primary_color,
        isNew: modpackData.is_new || false,
        isActive: modpackData.is_active !== false,
        isComingSoon: modpackData.is_coming_soon || false,
        youtubeEmbed: modpackData.youtube_embed || null,
        tiktokEmbed: modpackData.tiktok_embed || null,
        partnerId: modpackData.partner_id || null,
        fileSha256: latestVersion?.file_sha256 || null, // SHA256 for integrity verification
        allowCustomMods: modpackData.allow_custom_mods ?? true,
        allowCustomResourcepacks: modpackData.allow_custom_resourcepacks ?? true,
        customProtectedPaths: modpackData.custom_protected_paths || [],
        recommendedRam: modpackData.recommended_ram,
        // Features
        features: featuresResult.data?.map((feature: any) => ({
          title: getTranslation(feature.title_i18n),
          description: getTranslation(feature.description_i18n),
          icon: feature.icon,
        })) || [],
        // Images/Screenshots
        images: imagesResult.data?.map((image: any) => image.image_url) || [],
        // Collaborators
        collaborators: collaboratorsResult.data?.map((collab: any) => ({
          name: collab.name,
          role: collab.role,
          avatar: collab.avatar,
        })) || [],
        // Stats
        downloads: statsResult.data?.total_downloads || 0,
        playTime: statsResult.data?.total_playtime_hours || 0,
        rating: statsResult.data?.average_rating || null,
      };

      const detailsNow = Date.now();
      this.cache.set(cacheKey, { data: details, timestamp: detailsNow, expiresAt: detailsNow + CACHE_TTL.MODPACK_DETAILS });
      this.writePersistentCache(cacheKey, details);
      return details;
    } catch (error) {
      console.error('Error fetching modpack details from Supabase:', error);
      if (persisted) return persisted.data;
      return null;
    }
  }

  /**
   * Fetches all active partners from Supabase
   * Caches the result to avoid frequent DB calls
   */
  async fetchPartners(): Promise<any[]> {
    const cacheKey = 'partners_data';
    const cached = this.cache.get(cacheKey);
    const persisted = this.readPersistentCache<any[]>(cacheKey);

    if (cached && Date.now() - cached.timestamp < this.cacheTTL) {
      return cached.data;
    }
    if (persisted && Date.now() - persisted.timestamp < this.cacheTTL) {
      this.cache.set(cacheKey, { data: persisted.data, timestamp: persisted.timestamp, expiresAt: persisted.timestamp + CACHE_TTL.PARTNERS });
      return persisted.data;
    }

    try {
      console.log('Fetching partners from Supabase...');
      const { data, error } = await supabase
        .from('partners')
        .select('id, name')
        .eq('is_active', true);

      if (error) {
        console.error('Error fetching partners:', error);
        return [];
      }

      console.log(`✅ Loaded ${data?.length || 0} partners`);
      const partnersNow = Date.now();
      this.cache.set(cacheKey, { data: data || [], timestamp: partnersNow, expiresAt: partnersNow + CACHE_TTL.PARTNERS });
      this.writePersistentCache(cacheKey, data || []);
      return data || [];
    } catch (error) {
      console.error('Error fetching partners:', error);
      return [];
    }
  }

  getModpacksData(): ModpacksData | null {
    return this.modpacksData;
  }

  async getModpackStatus(modpackId: string): Promise<ModpackStatus> {
    if (!isTauriContext()) {
      // When not in Tauri context, return default status
      return 'not_installed';
    }

    try {
      const metadata = await this.getInstanceMetadata(modpackId);
      if (!metadata) {
        return 'not_installed';
      }

      const modpack = this.modpacksData?.modpacks.find((m: any) => m.id === modpackId);
      if (!modpack) {
        // Installed but not in the catalog (imported from a file): playable, with no
        // catalog version to compare. Same as the local instances loaded at startup.
        return 'installed';
      }

      if (metadata.version !== modpack.version) {
        return 'outdated';
      }

      return 'installed';
    } catch (error) {
      console.error(`Error getting status for modpack ${modpackId}:`, error);
      return 'error';
    }
  }

  async getInstanceMetadata(modpackId: string): Promise<InstanceMetadata | null> {
    try {
      const metadata = await safeInvoke<string>('get_instance_metadata', { modpackId });
      return metadata ? JSON.parse(metadata) : null;
    } catch (error) {
      if (!isTauriContext()) {
        console.warn('Tauri context not available for getting instance metadata');
        return null;
      }
      console.error('Error getting instance metadata:', error);
      return null;
    }
  }

  /**
   * Batch fetch of ALL instance metadata in a single IPC call.
   * Returns a map keyed by modpack id. Avoids N round-trips when loading lists.
   */
  async getAllInstanceMetadata(): Promise<Record<string, InstanceMetadata>> {
    if (!isTauriContext()) return {};
    try {
      const json = await safeInvoke<string>('get_all_instance_metadata');
      return json ? JSON.parse(json) : {};
    } catch (error) {
      console.error('Error getting all instance metadata:', error);
      return {};
    }
  }

  // Helper function to ensure modpack has required fields, refreshing data if needed
  private async ensureModpackHasRequiredFields(modpackId: string): Promise<any> {
    let modpack = this.modpacksData?.modpacks.find((m: any) => m.id === modpackId);

    // If not found in server list, try to load from local instance metadata
    if (!modpack) {
      try {
        const metadataJson = await safeInvoke<string | null>('get_instance_metadata', { modpackId });
        if (metadataJson) {
          const metadata = JSON.parse(metadataJson);
          // Create a modpack object from local metadata
          modpack = {
            id: metadata.id,
            name: metadata.name,
            description: '',
            version: metadata.version,
            minecraftVersion: metadata.minecraftVersion,
            modloader: metadata.modloader,
            modloaderVersion: metadata.modloaderVersion,
            urlModpackZip: '', // Local modpacks don't need download URL
            category: 'community',
            logo: '',
            backgroundImage: '',
          };
        } else {
          throw new Error('Modpack no encontrado');
        }
      } catch {
        throw new Error('Modpack no encontrado');
      }
    }

    // Check if modpack has modloaderVersion, if not, try to refresh data
    if (!modpack || !modpack.modloaderVersion) {
      console.warn(`⚠️ Modpack ${modpackId} missing modloaderVersion, attempting to refresh data...`);
      try {
        // Clear cache and fetch fresh data
        this.clearCache();
        await this.fetchModpacksData();

        // Try to find the modpack again with fresh data
        modpack = this.modpacksData?.modpacks.find((m: any) => m.id === modpackId);

        if (!modpack) {
          throw new Error('MODPACK_DATA_MISSING: modpack not found after refreshing data');
        }

        if (!modpack.modloaderVersion) {
          throw new Error(`MODPACK_DATA_MISSING: modpack ${modpackId} still has no modloaderVersion after refreshing`);
        }
      } catch (e) {
        console.warn(`Could not refresh modpack ${modpackId} data`, e);
      }
    }

    // For official/partner modpacks, ALWAYS fetch fresh security flags (custom allowed, sha256)
    // This ensures that if an admin changes permissions in DB, it is respected immediately without app restart
    if (modpack && (modpack.category === 'official' || modpack.category === 'partner')) {
      console.log(`🔒 verifying security flags for ${modpackId}...`);
      try {
        // We fetch full details to get fresh allow_custom_* and file_sha256
        const details = await this.fetchModpackDetails(modpackId);
        if (details) {
          // Update the local modpack object directly (which is a reference to the cache)
          modpack.allowCustomMods = details.allowCustomMods;
          modpack.allowCustomResourcepacks = details.allowCustomResourcepacks;
          modpack.customProtectedPaths = details.customProtectedPaths;
          modpack.fileSha256 = details.fileSha256;
          console.log(`✅ Security flags updated: mods=${modpack.allowCustomMods}, rp=${modpack.allowCustomResourcepacks}`);
        }
      } catch (e) {
        console.error(`Failed to refresh security flags`, e);
      }
    }



    return modpack;
  }

  // Transform frontend modpack structure to backend-expected structure
  private transformModpackForBackend(modpack: any) {
    if (!modpack.modloaderVersion) {
      throw new Error(`Modpack ${modpack.id} is missing modloaderVersion field. Please refresh the modpack data.`);
    }

    const transformed = {
      id: modpack.id,
      nombre: modpack.name, // Transform 'name' to 'nombre'
      descripcion: modpack.description || '', // Add missing field
      shortDescription: modpack.shortDescription || '', // Short description for cards
      version: modpack.version,
      minecraftVersion: modpack.minecraftVersion,
      modloader: modpack.modloader,
      modloaderVersion: modpack.modloaderVersion,
      logo: modpack.logo || '', // Use logo field directly
      backgroundImage: modpack.backgroundImage || modpack.banner || '', // Banner/background image
      urlModpackZip: modpack.urlModpackZip || '',
      category: modpack.category || null, // For cleanup/integrity behavior
      fileSha256: modpack.fileSha256 || null, // For download verification
      allowCustomMods: modpack.allowCustomMods, // Pass boolean directly (defaults to true in Rust if undefined)
      allowCustomResourcepacks: modpack.allowCustomResourcepacks,
      customProtectedPaths: modpack.customProtectedPaths, // Custom paths to protect
    };


    return transformed;
  }

  // Transform frontend UserSettings structure to backend-expected structure
  private async transformUserSettingsForBackend(settings: UserSettings) {
    // Get the current Supabase access token
    const authService = AuthService.getInstance();
    const supabaseAccessToken = await authService.getSupabaseAccessToken();

    const transformed = {
      username: settings.username,
      allocatedRam: settings.allocatedRam, // Keep camelCase, backend should handle it
      language: settings.language || 'en',
      authMethod: settings.authMethod,
      microsoftAccount: settings.microsoftAccount || null,
      clientToken: settings.clientToken || null,
      supabaseAccessToken: supabaseAccessToken,
      supabaseAnonKey: import.meta.env.VITE_SUPABASE_ANON_KEY,
      supabaseUrl: import.meta.env.VITE_SUPABASE_URL,
      enablePrereleases: settings.enablePrereleases || false,
      enableAnimations: settings.enableAnimations ?? true,
      maxConcurrentDownloads: concurrencySetting(settings.maxConcurrentDownloads, MAX_CONCURRENT_DOWNLOADS),
      maxConcurrentWrites: concurrencySetting(settings.maxConcurrentWrites, MAX_CONCURRENT_WRITES),
      jvmProfile: settings.jvmProfile ?? null,
      javaDistribution: settings.javaDistribution ?? null,
      // On unless the player turned it off
      backupWorldsBeforeUpdate: settings.backupWorldsBeforeUpdate !== false,
    };


    return transformed;
  }

  async installModpack(modpackId: string, _onProgress?: (_progress: ProgressInfo) => void): Promise<void> {
    const modpack = await this.ensureModpackHasRequiredFields(modpackId);

    if (!modpack.urlModpackZip) {
      throw new Error('Este servidor no requiere instalación de modpack');
    }

    try {
      // Set up progress listener if callback provided
      let unlistenProgress: (() => void) | null = null;

      if (isTauriContext()) {
        unlistenProgress = await listen(
          `modpack_progress_${modpackId}`,
          (_event: any) => {
            const data = _event.payload;
            if (data) {
              // Filtrar mensajes que no deben aparecer en currentFile
              let currentFile = '';
              if (data.detailMessage) {
                currentFile = data.detailMessage;
              } else if (data.message && !data.message.startsWith('downloading_modpack:')) {
                currentFile = data.message;
              }

              _onProgress?.({
                percentage: data.percentage || 0,
                currentFile: currentFile,
                downloadSpeed: data.downloadSpeed || '',
                eta: data.eta || '', // ETA del backend (por ahora vacío, se calcula en frontend)
                step: data.step || '',
                generalMessage: data.generalMessage || '',
                detailMessage: data.detailMessage || ''
              });
            }
          }
        );
      }

      try {
        // Transform the modpack structure to match backend expectations
        const transformedModpack = this.transformModpackForBackend(modpack);
        const transformedSettings = await this.transformUserSettingsForBackend(this.userSettings);

        await safeInvoke('install_modpack_with_minecraft', {
          modpack: transformedModpack,
          settings: transformedSettings
        });
      } finally {
        // Clean up event listener
        if (unlistenProgress) {
          unlistenProgress();
        }
      }
    } catch (error) {
      if (!isTauriContext()) {
        throw new Error('This feature requires running the app with Tauri (npm run tauri:dev instead of npm run dev).');
      }
      console.error('Error installing modpack:', error);
      // Keep the real cause: the UI maps it to a translated "known error" dialog
      throw error instanceof Error ? error : new Error(String(error));
    }
  }

  async updateModpack(modpackId: string, _onProgress?: (_progress: ProgressInfo) => void): Promise<any[]> {
    // Las actualizaciones usan la misma función que instalación con tracking de fallos
    // pero el backend detecta automáticamente si es instalación inicial o actualización
    return this.installModpackWithFailedTracking(modpackId, _onProgress);
  }

  async launchModpack(modpackId: string): Promise<void> {

    try {
      // Retrieve modpack info (ensuring we have modloaderVersion etc.)
      // This will automatically handle local community modpacks if not in server list.
      const modpack = await this.ensureModpackHasRequiredFields(modpackId);

      // RAM Safety Check
      if (isTauriContext()) {
        try {
          // Get current instance metadata for memory allocation settings
          const metadata = await this.getInstanceMetadata(modpackId);

          // Only check if user is using "recommended" allocation (or default which might imply recommended behavior)
          if (metadata && metadata.recommendedRam && (metadata.ramAllocation === 'recommended' || !metadata.ramAllocation)) {
            // Get accurate system memory from Rust backend (Bytes)
            const systemRamBytes = await safeInvoke<number>('get_system_memory');
            const systemRamGB = systemRamBytes / 1024 / 1024 / 1024;

            if (systemRamGB) {
              const recommendedGB = metadata.recommendedRam / 1024;
              // Safety buffer: System RAM - 1.5GB (OS overhead)
              const safeLimit = systemRamGB - 1.5;

              if (recommendedGB > safeLimit) {
                console.warn(`⚠️ Recommended RAM (${recommendedGB.toFixed(1)}GB) is unsafe for System RAM (${systemRamGB.toFixed(1)}GB). Switching to Global settings.`);

                // Force switch to 'global' to prevent OOM/Crash
                await safeInvoke('update_instance_ram_settings', {
                  modpackId: modpackId,
                  ramAllocation: 'global',
                  customRam: null
                });
                // Tell the player instead of changing their setting silently
                toast(i18next.t('settings.ramWarning.recommendedAdjusted', {
                  recommended: recommendedGB.toFixed(1),
                  ram: (this.userSettings.allocatedRam / 1024).toFixed(1),
                }), { icon: '⚠️', duration: 8000 });
              }
            }
          }

          // The player's own choice (global or custom) is kept, but warn if it can't fit
          const usesRecommended = metadata?.recommendedRam && (metadata.ramAllocation === 'recommended' || !metadata.ramAllocation);
          if (!usesRecommended) {
            const chosenRam = metadata?.ramAllocation === 'custom' && metadata.customRam
              ? metadata.customRam
              : this.userSettings.allocatedRam;
            const systemBytes = await safeInvoke<number>('get_system_memory');
            if (ramExceedsSystem(chosenRam, systemBytes)) {
              toast(i18next.t('settings.ramWarning.choiceTooHigh', {
                ram: (chosenRam / 1024).toFixed(1),
                system: (systemBytes / 1024 / 1024 / 1024).toFixed(1),
              }), { icon: '⚠️', duration: 8000 });
            }
          }
        } catch (e) {
          console.error('Error during RAM safety check:', e);
        }
      }

      // Verify integrity before launching (anti-cheat for official/partner modpacks)
      if (isTauriContext()) {
        console.log('🔐 Verifying modpack integrity before launch...');

        // Verify integrity (passing authoritative flags from DB/Server)
        // This prevents users from bypassing restrictions by editing instance.json locally
        // If modpack data is missing (offline/error), we pass null and relies on local metadata (less secure but functional)

        const integrityResult = await safeInvoke<{
          isValid: boolean;
          issues: string[];
          reason?: string;
          outdated?: boolean;
        }>('verify_instance_integrity', {
          modpackId: modpackId,
          expectedZipSha256: modpack?.fileSha256 || null,
          overrideAllowCustomMods: modpack?.allowCustomMods ?? null,
          overrideAllowCustomResourcepacks: modpack?.allowCustomResourcepacks ?? null,
          // Also from the server: editing the category in instance.json must not turn
          // the check off
          overrideCategory: modpack?.category ?? null,
        });

        if (integrityResult.outdated) {
          // A newer version was published: ask to update, this is not an anti-cheat failure
          throw new Error(`MODPACK_OUTDATED: ${integrityResult.issues.join('; ')}`);
        }

        if (!integrityResult.isValid) {
          console.warn('⚠️ Integrity check failed:', integrityResult.issues);

          // Filter out "UnauthorizedFile" issues if we are in "permissive" mode
          // But since we are passing flags to the backend, the backend should have already filtered them
          // based on the Authoritative flags we just sent.

          // If there are issues, we must STOP launch and ask for repair
          // Unless it's just a warning or community pack
          if (integrityResult.issues.length > 0) {
            console.error('⛔ Critical integrity issues found:', integrityResult.issues);
            // Throw specific error for UI handling
            throw new IntegrityError(integrityResult.issues);
          }
        } else {
          console.log('✅ Integrity verification passed');
        }
      }

      // Transform the modpack structure to match backend expectations
      // CRITICAL: Clear urlModpackZip when launching to prevent Rust from attempting to download it
      // if we are offline. Note that integrity check has already passed or been skipped.
      // We clone the object to avoid modifying the reference in modpacksData
      const modpackForLaunch = { ...modpack, urlModpackZip: '' };
      const transformedModpack = this.transformModpackForBackend(modpackForLaunch);
      const transformedSettings = await this.transformUserSettingsForBackend(this.userSettings);

      console.log('🚀 Launching modpack with payload:', JSON.stringify(transformedModpack, null, 2));

      await safeInvoke('launch_modpack_action', {
        modpack: transformedModpack,
        settings: transformedSettings
      });
    } catch (error) {
      if (!isTauriContext()) {
        throw new Error('This feature requires running the app with Tauri (npm run tauri:dev instead of npm run dev).');
      }
      console.error('Error launching modpack:', error);
      // Tauri command errors arrive as plain strings: wrap them without losing the text
      // (e.g. MICROSOFT_SESSION_EXPIRED must reach the UI to show the right dialog)
      throw error instanceof Error ? error : new Error(String(error));
    }
  }

  /**
   * Light repair - ONLY reinstalls Minecraft dependencies (libraries, assets, Java, modloader).
   * Does NOT touch modpack mods at all. Use this when game won't launch due to corrupted
   * Minecraft installation (launcher-related errors), matching Modrinth's repair behavior.
   */
  async repairModpack(modpackId: string, _onProgress?: (_progress: ProgressInfo) => void): Promise<any[]> {
    let unlistenProgress: (() => void) | undefined;
    let lastPercentage = 0; // Track last valid percentage

    // Setup progress listener
    if (_onProgress && isTauriContext()) {
      unlistenProgress = await listen(
        `modpack-progress-${modpackId}`,
        (_event: any) => {
          const data = _event.payload;
          if (data) {
            // -1 from backend means "don't update percentage" - keep previous value
            if (data.percentage >= 0) {
              lastPercentage = data.percentage;
            }
            _onProgress({
              percentage: lastPercentage,
              currentFile: data.detailMessage || '',
              downloadSpeed: '',
              eta: '',
              step: data.step || 'repairing',
              generalMessage: data.generalMessage || i18next.t('progress.startingRepair'),
              detailMessage: data.detailMessage || ''
            });
          }
        }
      );
    }

    try {
      console.log(`🔧 Starting Minecraft repair for modpack: ${modpackId}`);

      if (_onProgress) {
        _onProgress({
          percentage: 0,
          currentFile: '',
          downloadSpeed: '',
          eta: '',
          step: 'repairing',
          generalMessage: i18next.t('progress.startingRepair'),
          detailMessage: i18next.t('progress.reinstallingMinecraftDeps', 'Reinstalling Minecraft dependencies...')
        });
      }

      // Call new repair_minecraft command - ONLY reinstalls Minecraft deps, NOT mods
      const transformedSettings = await this.transformUserSettingsForBackend(this.userSettings);
      await safeInvoke('repair_minecraft', {
        modpackId,
        settings: transformedSettings
      });

      console.log(`✅ Minecraft repair completed for modpack: ${modpackId}`);
      return []; // No failed mods since we don't touch mods

    } catch (error) {
      console.error(`❌ Minecraft repair failed for modpack: ${modpackId}`, error);

      if (error instanceof Error) {
        const originalMessage = error.message;

        if (originalMessage.includes('authentication') ||
          originalMessage.includes('forbidden') ||
          originalMessage.includes('network') ||
          originalMessage.includes('download') ||
          originalMessage.includes('extraction') ||
          originalMessage.includes('permission') ||
          originalMessage.includes('space') ||
          originalMessage.includes('java')) {
          throw error;
        }

        const repairError = new Error(`Repair failed: ${originalMessage}`);
        repairError.stack = error.stack;
        throw repairError;
      }

      throw new Error(`Repair failed: ${String(error)}`);
    } finally {
      // Clean up event listener
      if (unlistenProgress) {
        unlistenProgress();
      }
    }
  }

  /**
   * Aggressive reinstall - resets instance to clean state, removing user-added mods.
   * Use this to completely restore the modpack to its original state.
   */
  async reinstallModpack(modpackId: string, _onProgress?: (_progress: ProgressInfo) => void): Promise<any[]> {
    try {
      console.log(`🔄 Starting full reinstall for modpack: ${modpackId}`);

      if (_onProgress) {
        _onProgress({
          percentage: 0,
          currentFile: '',
          downloadSpeed: '',
          eta: '',
          step: 'checking',
          generalMessage: i18next.t('progress.startingReinstall', 'Reinstalling modpack...'),
          detailMessage: i18next.t('progress.resettingInstance', 'Resetting instance to clean state')
        });
      }

      // Aggressive reinstall - forceCleanInstall=true triggers full cleanup
      // Will remove ALL files not in the modpack manifest
      const failedMods = await this.installModpackWithFailedTracking(modpackId, _onProgress, true);

      console.log(`✅ Full reinstall completed for modpack: ${modpackId}`, { failedMods: failedMods.length });
      return failedMods;

    } catch (error) {
      console.error(`❌ Reinstall failed for modpack: ${modpackId}`, error);

      if (error instanceof Error) {
        const originalMessage = error.message;

        if (originalMessage.includes('authentication') ||
          originalMessage.includes('forbidden') ||
          originalMessage.includes('network') ||
          originalMessage.includes('download') ||
          originalMessage.includes('extraction') ||
          originalMessage.includes('permission') ||
          originalMessage.includes('space') ||
          originalMessage.includes('java')) {
          throw error;
        }

        const reinstallError = new Error(`Reinstall failed: ${originalMessage}`);
        reinstallError.stack = error.stack;
        throw reinstallError;
      }

      throw new Error(`Reinstall failed: ${String(error)}`);
    }
  }

  /**
   * Reinstall of a modpack imported from a file. The launcher does not keep that file
   * and it is not in the catalog, so the player picks it again. Returns false when the
   * player closes the file picker. Throws IMPORT_FILE_MISMATCH for another modpack's file.
   */
  async reinstallImportedModpack(modpackId: string, onProgress?: (_progress: ProgressInfo) => void): Promise<boolean> {
    const filePath = await open({
      multiple: false,
      filters: [{ name: 'Modpack', extensions: ['mrpack', 'zip'] }],
      title: i18next.t('profileOptions.reinstall.pickFileTitle'),
    });
    if (typeof filePath !== 'string') return false;

    await this.installModpackFromZip(filePath, onProgress, { expectedId: modpackId, forceCleanInstall: true });
    return true;
  }



  // Método para limpiar caché manualmente
  clearCache(): void {
    this.cache.clear();
    // Remove all LK_CACHE:* keys from localStorage
    if (typeof window !== 'undefined' && window.localStorage) {
      const keysToRemove: string[] = [];
      for (let i = 0; i < localStorage.length; i++) {
        const key = localStorage.key(i);
        if (key && key.startsWith('LK_CACHE:')) {
          keysToRemove.push(key);
        }
      }
      keysToRemove.forEach(key => localStorage.removeItem(key));
    }

    // Dispatch a custom event to notify all listeners that cache has been cleared
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('luminakraft:cache-cleared'));
    }
  }

  // ---- Persistent cache helpers (localStorage) ----
  private readPersistentCache<T = any>(key: string): CacheEntry<T> | null {
    try {
      const raw = localStorage.getItem(`LK_CACHE:${key}`);
      if (!raw) return null;
      const parsed = JSON.parse(raw);
      if (parsed && typeof parsed.timestamp === 'number' && 'data' in parsed) {
        return parsed as CacheEntry<T>;
      }
      return null;
    } catch (_) {
      return null;
    }
  }

  private writePersistentCache<T = any>(key: string, data: T): void {
    try {
      const persistNow = Date.now();
      const entry: CacheEntry<T> = { data, timestamp: persistNow, expiresAt: persistNow + CACHE_TTL.MODPACKS };
      localStorage.setItem(`LK_CACHE:${key}`, JSON.stringify(entry));
    } catch (_) {
      // ignore
    }
  }

  private generateClientToken(): string {
    // Generate URL-safe random token
    const bytes = new Uint8Array(24);
    if (typeof crypto !== 'undefined' && (crypto as any).getRandomValues) {
      (crypto as any).getRandomValues(bytes);
    } else {
      for (let i = 0; i < bytes.length; i++) bytes[i] = Math.floor(Math.random() * 256);
    }
    let binary = '';
    for (let i = 0; i < bytes.length; i++) binary += String.fromCharCode(bytes[i]);
    const base64 = typeof btoa === 'function' ? btoa(binary) : Buffer.from(binary, 'binary').toString('base64');
    return base64.replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
  }

  /**
   * Get backend information
   * This replaces the old API info endpoint
   */
  async getAPIInfo(): Promise<any> {
    try {
      // Check if backend is available
      const isHealthy = await this.checkAPIHealth();

      return {
        backend: 'LuminaKraft Services',
        status: isHealthy ? 'online' : 'offline',
        version: '1.0.0',
        features: ['modpacks', 'authentication', 'statistics', 'file-storage']
      };
    } catch (error) {
      console.error('Error getting backend info:', error);
      return {
        backend: 'LuminaKraft Services',
        status: 'offline',
        version: '1.0.0',
        features: []
      };
    }
  }

  // Método para cambiar idioma
  async changeLanguage(language: string): Promise<void> {
    this.userSettings.language = language;
    this.saveUserSettings({ language });

    // Actualizar localStorage para i18n
    localStorage.setItem('LuminaKraftLauncher-language', language);

    // Limpiar caché de traducciones y características para forzar recarga completa
    const keysToDelete = Array.from(this.cache.keys()).filter(key =>
      key.startsWith('translations_') || key.startsWith('features_')
    );
    keysToDelete.forEach(key => this.cache.delete(key));
  }

  // Check if we're running in Tauri context
  isTauriAvailable(): boolean {
    return isTauriContext();
  }

  async removeModpack(modpackId: string): Promise<void> {
    try {
      console.log('🔧 LauncherService: Removing modpack', modpackId);
      await safeInvoke('remove_modpack', { modpackId });
      console.log('✅ LauncherService: Modpack removed successfully');
    } catch (error) {
      console.error('❌ LauncherService: Error removing modpack:', error);
      if (!isTauriContext()) {
        throw new Error('This feature requires running the app with Tauri (npm run tauri:dev instead of npm run dev).');
      }
      console.error('Error removing modpack:', error);
      throw new Error(`Could not remove the modpack: ${error instanceof Error ? error.message : String(error)}`);
    }
  }

  async openInstanceFolder(modpackId: string): Promise<void> {
    try {
      console.log('📂 LauncherService: Opening instance folder for', modpackId);
      await safeInvoke('open_instance_folder', { modpackId });
      console.log('✅ LauncherService: Instance folder opened successfully');
    } catch (error) {
      console.error('❌ LauncherService: Error opening instance folder:', error);
      if (!isTauriContext()) {
        throw new Error('This feature requires running the app with Tauri (npm run tauri:dev instead of npm run dev).');
      }
      console.error('Error opening instance folder:', error);
      throw new Error(`Could not open the instance folder: ${error instanceof Error ? error.message : String(error)}`);
    }
  }

  async installModpackWithFailedTracking(modpackId: string, _onProgress?: (_progress: ProgressInfo) => void, forceCleanInstall: boolean = false): Promise<any[]> {
    const modpack = await this.ensureModpackHasRequiredFields(modpackId);

    let unlistenProgress: (() => void) | undefined;
    let lastPercentage = 0; // Track last valid percentage

    // Configurar listener de progreso si se proporciona callback
    if (_onProgress && isTauriContext()) {
      unlistenProgress = await listen(
        `modpack-progress-${modpackId}`,
        (_event: any) => {
          const data = _event.payload;
          if (data) {
            // Filtrar mensajes que no deben aparecer en currentFile
            let currentFile = '';
            if (data.detailMessage) {
              currentFile = data.detailMessage;
            } else if (data.message && !data.message.startsWith('downloading_modpack:')) {
              currentFile = data.message;
            }

            // -1 from backend means "don't update percentage" - keep previous value
            if (data.percentage >= 0) {
              lastPercentage = data.percentage;
            }

            _onProgress({
              percentage: lastPercentage,
              currentFile: currentFile,
              downloadSpeed: data.downloadSpeed || '',
              eta: data.eta || '', // ETA del backend (por ahora vacío, se calcula en frontend)
              step: data.step || '',
              generalMessage: data.generalMessage || '',
              detailMessage: data.detailMessage || ''
            });
          }
        }
      );
    }

    try {
      // Transform the modpack structure to match backend expectations
      const transformedModpack = this.transformModpackForBackend(modpack);
      const transformedSettings = await this.transformUserSettingsForBackend(this.userSettings);

      const failedMods = await safeInvoke<any[]>('install_modpack_with_failed_tracking', {
        modpack: transformedModpack,
        settings: transformedSettings,
        forceCleanInstall: forceCleanInstall  // true = aggressive cleanup that resets to clean state
      });

      return failedMods;
    } finally {
      // Clean up event listener
      if (unlistenProgress) {
        unlistenProgress();
      }
    }
  }

  async stopInstance(instanceId: string): Promise<void> {
    if (!isTauriContext()) {
      throw new Error('This function requires running the application with Tauri.');
    }
    try {
      await safeInvoke('stop_instance', { instanceId });
    } catch (error) {
      console.error('Error stopping instance:', error);
      throw new Error('Error stopping instance');
    }
  }

  /**
   * Check if a string is a valid UUID
   */
  private isValidUUID(str: string): boolean {
    const uuidRegex = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
    return uuidRegex.test(str);
  }

  /**
   * Check rate limit before download and track if allowed
   * Returns rate limit info including whether download is allowed
   * @throws Error if rate limit exceeded
   */
  async checkDownloadRateLimit(modpackId: string, clientToken?: string): Promise<{
    allowed: boolean;
    limit: number;
    remaining: number;
    resetAt: string;
    isAuthenticated: boolean;
    isDiscordMember: boolean;
    errorCode?: string;
    message: string;
  }> {
    // Local modpacks don't have rate limits
    const uuidRegex = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;
    if (!uuidRegex.test(modpackId)) {
      return {
        allowed: true,
        limit: 999,
        remaining: 999,
        resetAt: new Date(Date.now() + 3600000).toISOString(),
        isAuthenticated: false,
        isDiscordMember: false,
        message: 'Local modpack'
      };
    }

    console.log('🔐 Rate limit check - clientToken:', clientToken ? `${clientToken.substring(0, 10)}...` : 'NULL/UNDEFINED');

    const { data, error } = await supabase.rpc('track_download_with_limit', {
      p_modpack_id: modpackId,
      p_client_token: clientToken || null  // Ensure null, not undefined
    } as any) as { data: any; error: any };

    if (error) {
      console.error('Error checking download rate limit:', error);
      throw new Error('Failed to check download rate limit');
    }

    const result = {
      allowed: data.allowed,
      limit: data.limit,
      remaining: data.remaining,
      resetAt: data.reset_at,
      isAuthenticated: data.is_authenticated,
      isDiscordMember: data.is_discord_member,
      message: data.message
    };

    console.log('Rate limit check:', result.message);
    return result;
  }

  /**
   * Update playtime for a modpack in Supabase stats
   * @param modpackId The modpack ID
   * @param hours Number of hours played
   */
  async updatePlaytime(modpackId: string, hours: number): Promise<void> {
    try {
      // Get current user ID (anonymous or authenticated)
      const { data: { user } } = await supabase.auth.getUser();
      const userId = user?.id || null;

      if (!userId) {
        console.warn('Cannot update playtime for anonymous user');
        return;
      }

      const { error } = await supabase.rpc('update_playtime', {
        p_modpack_id: modpackId,
        p_user_id: userId,
        p_hours: hours
      } as any) as { error: any };

      if (error) {
        console.error('Error updating playtime:', error);
      } else {
        console.log(`✅ Playtime updated for modpack: ${modpackId} (${hours}h)`);
      }
    } catch (error) {
      console.error('Error updating playtime:', error);
      // Don't throw - stats tracking should not break the main flow
    }
  }

  /**
   * Check if a modpack has updates available
   * Returns the latest version info if an update is available
   */
  async checkForModpackUpdate(modpackId: string): Promise<{
    hasUpdate: boolean;
    currentVersion?: string;
    latestVersion?: string;
    changelog?: string;
  }> {
    try {
      // Get current installed version
      const metadata = await this.getInstanceMetadata(modpackId);
      if (!metadata) {
        return { hasUpdate: false };
      }

      // Get latest version from Supabase
      const { data: modpackData, error } = await supabase
        .from('modpacks')
        .select('version')
        .eq('id', modpackId)
        .eq('is_active', true)
        .single() as { data: any; error: any };

      if (error || !modpackData) {
        console.error('Error checking for modpack update:', error);
        return { hasUpdate: false };
      }

      const hasUpdate = metadata.version !== modpackData.version;

      if (hasUpdate) {
        // Get changelog for the new version
        const changelog = await this.getVersionChangelog(modpackId, modpackData.version);

        return {
          hasUpdate: true,
          currentVersion: metadata.version,
          latestVersion: modpackData.version,
          changelog
        };
      }

      return { hasUpdate: false };
    } catch (error) {
      console.error('Error checking for modpack update:', error);
      return { hasUpdate: false };
    }
  }

  /**
   * Get changelog for a specific version
   */
  async getVersionChangelog(modpackId: string, version: string): Promise<string> {
    try {
      const lang = this.userSettings.language || 'en';

      const { data, error } = await supabase
        .from('modpack_versions')
        .select('changelog_i18n')
        .eq('modpack_id', modpackId)
        .eq('version', version)
        .single() as { data: any; error: any };

      if (error || !data) {
        return '';
      }

      // Get translation
      const changelog = data.changelog_i18n;
      return changelog?.[lang] || changelog?.['en'] || '';
    } catch (error) {
      console.error('Error getting version changelog:', error);
      return '';
    }
  }

  /**
   * Get version history for a modpack
   */
  async getModpackVersionHistory(modpackId: string): Promise<any[]> {
    try {
      const lang = this.userSettings.language || 'en';

      const { data, error } = await supabase
        .from('modpack_versions')
        .select('*')
        .eq('modpack_id', modpackId)
        .order('created_at', { ascending: false });

      if (error) {
        console.error('Error getting version history:', error);
        return [];
      }

      // Transform to include translated changelog
      return data?.map((version: any) => ({
        version: version.version,
        changelog: version.changelog_i18n?.[lang] || version.changelog_i18n?.['en'] || '',
        fileUrl: version.file_url,
        fileSize: version.file_size,
        fileSha256: version.file_sha256,
        minecraftVersion: version.minecraft_version,
        modloaderVersion: version.modloader_version,
        createdAt: version.created_at,
      })) || [];
    } catch (error) {
      console.error('Error getting version history:', error);
      return [];
    }
  }

  /**
   * Install a specific version of a modpack
   */
  async installModpackVersion(modpackId: string, versionData: any, _onProgress?: (_progress: ProgressInfo) => void): Promise<void> {
    const modpack = await this.ensureModpackHasRequiredFields(modpackId);

    // Create a modified modpack object with the specific version data
    const versionModpack = {
      ...modpack,
      version: versionData.version,
      urlModpackZip: versionData.fileUrl,
      minecraftVersion: versionData.minecraftVersion || modpack.minecraftVersion,
      modloaderVersion: versionData.modloaderVersion || modpack.modloaderVersion,
      fileSha256: versionData.fileSha256
    };

    if (!versionModpack.urlModpackZip) {
      throw new Error('NO_DOWNLOAD_FILE: this version has no file available for download');
    }

    // Use the same installation logic as standard install
    try {
      // Set up progress listener if callback provided
      let unlistenProgress: (() => void) | null = null;
      let lastPercentage = 0;

      if (isTauriContext()) {
        unlistenProgress = await listen(
          `modpack_progress_${modpackId}`,
          (_event: any) => {
            const data = _event.payload;
            if (data) {
              let currentFile = '';
              if (data.detailMessage) {
                currentFile = data.detailMessage;
              } else if (data.message && !data.message.startsWith('downloading_modpack:')) {
                currentFile = data.message;
              }

              if (data.percentage >= 0) {
                lastPercentage = data.percentage;
              }

              _onProgress?.({
                percentage: lastPercentage,
                currentFile: currentFile,
                downloadSpeed: data.downloadSpeed || '',
                eta: data.eta || '',
                step: data.step || '',
                generalMessage: data.generalMessage || '',
                detailMessage: data.detailMessage || ''
              });
            }
          }
        );
      }

      try {
        const transformedModpack = this.transformModpackForBackend(versionModpack);
        const transformedSettings = await this.transformUserSettingsForBackend(this.userSettings);

        // Use the same command as the normal install button for consistent Lyceris progress
        await safeInvoke('install_modpack_with_minecraft', {
          modpack: transformedModpack,
          settings: transformedSettings
        });

      } finally {
        if (unlistenProgress) {
          unlistenProgress();
        }
      }
    } catch (error) {
      if (!isTauriContext()) {
        throw new Error('This feature requires running the app with Tauri (npm run tauri:dev instead of npm run dev).');
      }
      console.error('Error installing modpack version:', error);
      throw error;
    }
  }

  /**
   * Install a modpack from a local ZIP file
   * Extracts manifest, creates temporary modpack object, and installs
   */
  async installModpackFromZip(
    filePath: string,
    onProgress?: (_progress: ProgressInfo) => void,
    options: { expectedId?: string; forceCleanInstall?: boolean } = {}
  ): Promise<void> {
    if (!isTauriContext()) {
      throw new Error('This feature requires running the app with Tauri (npm run tauri:dev instead of npm run dev).');
    }

    try {
      // Read the ZIP file from the path to extract manifest
      // Read the ZIP file from the path to extract manifest
      const zipBuffer = await readFile(filePath);

      // Extract and parse manifest from ZIP using JSZip
      const zip = await JSZip.loadAsync(zipBuffer);

      // Try Modrinth format first (modrinth.index.json)
      const modrinthManifestFile = zip.file('modrinth.index.json');
      // Then try CurseForge format (manifest.json)
      const curseforgeManifestFile = zip.file('manifest.json');

      let manifest: any;
      let isModrinth = false;

      if (modrinthManifestFile) {
        const manifestText = await modrinthManifestFile.async('text');
        manifest = JSON.parse(manifestText);
        isModrinth = true;
      } else if (curseforgeManifestFile) {
        const manifestText = await curseforgeManifestFile.async('text');
        manifest = JSON.parse(manifestText);
      } else {
        throw new Error('No manifest found in ZIP file (expected manifest.json or modrinth.index.json)');
      }

      // Same id as LauncherContext uses for the UI state and the Cancel button
      const safeName = importedModpackId(manifest.name, filePath);
      const modpackName = importedModpackName(manifest.name, filePath);

      // Reinstall: a file of another modpack would install into a different folder
      if (options.expectedId && safeName !== options.expectedId) {
        throw new Error(`IMPORT_FILE_MISMATCH: the file is "${modpackName}", not ${options.expectedId}`);
      }

      // Parse modloader info based on manifest type
      let minecraftVersion = '1.20.1';
      let modloader = 'forge';
      let modloaderVersion = '47.0.0';

      if (isModrinth) {
        // Modrinth stores modloader in dependencies map
        const deps = manifest.dependencies || {};
        minecraftVersion = deps['minecraft'] || '1.20.1';

        if (deps['forge']) {
          modloader = 'forge';
          modloaderVersion = deps['forge'];
        } else if (deps['neoforge']) {
          modloader = 'neoforge';
          modloaderVersion = deps['neoforge'];
        } else if (deps['fabric-loader']) {
          modloader = 'fabric';
          modloaderVersion = deps['fabric-loader'];
        } else if (deps['quilt-loader']) {
          modloader = 'quilt';
          modloaderVersion = deps['quilt-loader'];
        }
      } else {
        // CurseForge format
        minecraftVersion = manifest.minecraft?.version || '1.20.1';
        const modLoaderEntry = manifest.minecraft?.modLoaders?.[0]?.id || 'forge-47.0.0';
        const parts = modLoaderEntry.split('-');
        modloader = parts[0] || 'forge';
        modloaderVersion = parts.slice(1).join('-') || '47.0.0';
      }

      const tempModpack = {
        id: safeName,
        name: modpackName,
        description: manifest.description || manifest.summary || '',
        version: manifest.version || manifest.versionId || '1.0.0',
        minecraftVersion,
        modloader,
        modloaderVersion,
        logo: '',
        urlModpackZip: '', // Will be set by backend from temp file
      };

      // Transform settings
      const transformedSettings = await this.transformUserSettingsForBackend(this.userSettings);

      // Set up progress listener
      let unlistenProgress: (() => void) | null = null;

      if (onProgress) {
        unlistenProgress = await listen(
          `modpack_progress_${tempModpack.id}`,
          (event: any) => {
            const data = event.payload;
            if (data) {
              let currentFile = '';
              if (data.detailMessage) {
                currentFile = data.detailMessage;
              } else if (data.message && !data.message.startsWith('downloading_modpack:')) {
                currentFile = data.message;
              }

              onProgress({
                percentage: data.percentage || 0,
                currentFile: currentFile,
                downloadSpeed: data.downloadSpeed || '',
                eta: data.eta || '',
                step: data.step || '',
                generalMessage: data.generalMessage || '',
                detailMessage: data.detailMessage || ''
              });
            }
          }
        );
      }

      try {
        // Call the backend command to install from local ZIP (pass file path, not bytes)
        await safeInvoke('install_modpack_from_local_zip', {
          zipPath: filePath,
          modpack: tempModpack,
          settings: transformedSettings,
          forceCleanInstall: options.forceCleanInstall ?? false,
        });
      } finally {
        if (unlistenProgress) {
          unlistenProgress();
        }
      }
    } catch (error) {
      // A cancel asked for by the player is not an error; the caller reports it
      if (!String(error instanceof Error ? error.message : error).includes('INSTALL_CANCELLED')) {
        console.error('Error installing modpack from ZIP:', error);
      }
      throw error;
    }
  }

  // Java-specific helper methods removed – Lyceris handles runtimes automatically.

  // ============================================================================
  // STATISTICS AND PLAYTIME TRACKING
  // ============================================================================

  /**
   * Get comprehensive statistics for a modpack
   */
  async getModpackStats(modpackId: string): Promise<{
    totalDownloads: number;
    totalPlaytime: number;
    activePlayers: number;
    uniquePlayers: number;
    averageRating: number | null;
  } | null> {
    try {
      if (!this.isValidUUID(modpackId)) {
        return null;
      }

      const { data, error } = await supabase.rpc('get_modpack_stats', {
        p_modpack_id: modpackId
      } as any) as { data: any; error: any };

      if (error) {
        console.error('Error getting modpack stats:', error);
        return null;
      }

      return {
        totalDownloads: data.total_downloads || 0,
        totalPlaytime: data.total_playtime || 0,
        activePlayers: data.active_players || 0,
        uniquePlayers: data.unique_players || 0,
        averageRating: data.average_rating
      };
    } catch (error) {
      console.error('Error getting modpack stats:', error);
      return null;
    }
  }

  /**
   * Get personal statistics for current user and modpack
   */
  async getUserModpackStats(modpackId: string): Promise<{
    downloads: number;
    playtimeHours: number;
    lastPlayed: string | null;
    rating: number | null;
  } | null> {
    try {
      if (!this.isValidUUID(modpackId)) {
        // For local modpacks, get from localStorage
        return this.getLocalPlaytime(modpackId);
      }

      const { data: { user } } = await supabase.auth.getUser();
      if (!user) {
        // Anonymous user - get from localStorage
        return this.getLocalPlaytime(modpackId);
      }

      const { data, error } = await supabase.rpc('get_user_modpack_stats', {
        p_modpack_id: modpackId,
        p_user_id: user.id
      } as any) as { data: any; error: any };

      if (error) {
        console.error('Error getting user modpack stats:', error);
        return null;
      }

      return {
        downloads: data.downloads || 0,
        playtimeHours: data.playtime_hours || 0,
        lastPlayed: data.last_played,
        rating: data.rating
      };
    } catch (error) {
      console.error('Error getting user modpack stats:', error);
      return null;
    }
  }

  /**
   * Update active status (called every 2 minutes while Minecraft is running)
   */
  async updateActiveStatus(modpackId: string): Promise<void> {
    try {
      if (!this.isValidUUID(modpackId)) {
        return;
      }

      const { data: { user } } = await supabase.auth.getUser();
      if (!user) {
        return; // Anonymous users don't track active status
      }

      const { error } = await supabase.rpc('update_active_status', {
        p_modpack_id: modpackId,
        p_user_id: user.id
      } as any) as { error: any };

      if (error) {
        console.error('Error updating active status:', error);
      }
    } catch (error) {
      console.error('Error updating active status:', error);
    }
  }

  /**
   * Add playtime for a modpack (hybrid: BD for all, local as backup)
   * @param hoursPlayed - Hours played in this session (can be decimal, e.g., 0.5)
   *
   * Authenticated users: individual tracking with user_id
   * Anonymous users: aggregated tracking with user_id = NULL
   */
  async addPlaytime(modpackId: string, hoursPlayed: number): Promise<void> {
    try {
      // Always save to localStorage first (for quick access and backup)
      this.saveLocalPlaytime(modpackId, hoursPlayed);

      // If valid UUID, also save to database (both authenticated and anonymous)
      if (this.isValidUUID(modpackId)) {
        const { data: { user } } = await supabase.auth.getUser();

        // Authenticated users: use their user_id
        // Anonymous users: use NULL (aggregated stats)
        const userId = (user && user.role === 'authenticated') ? user.id : null;

        const { error } = await supabase.rpc('add_playtime', {
          p_modpack_id: modpackId,
          p_user_id: userId,
          p_hours_played: hoursPlayed
        } as any) as { error: any };

        if (error) {
          console.error('Error adding playtime to database:', error);
        } else {
          console.log(`Playtime added to database: ${hoursPlayed.toFixed(2)}h (${userId ? 'authenticated' : 'anonymous'})`);
        }
      }

      console.log(`Playtime tracked: ${hoursPlayed.toFixed(2)}h for ${modpackId}`);
    } catch (error) {
      console.error('Error adding playtime:', error);
    }
  }

  /**
   * Get local playtime from localStorage
   */
  private getLocalPlaytime(modpackId: string): {
    downloads: number;
    playtimeHours: number;
    lastPlayed: string | null;
    rating: number | null;
  } {
    try {
      const key = `playtime_${modpackId}`;
      const data = localStorage.getItem(key);
      if (data) {
        return JSON.parse(data);
      }
    } catch (error) {
      console.error('Error getting local playtime:', error);
    }

    return {
      downloads: 0,
      playtimeHours: 0,
      lastPlayed: null,
      rating: null
    };
  }

  /**
   * Save playtime to localStorage
   */
  private saveLocalPlaytime(modpackId: string, hoursPlayed: number): void {
    try {
      const key = `playtime_${modpackId}`;
      const existing = this.getLocalPlaytime(modpackId);

      const updated = {
        downloads: existing.downloads,
        playtimeHours: existing.playtimeHours + hoursPlayed,
        lastPlayed: new Date().toISOString(),
        rating: existing.rating
      };

      localStorage.setItem(key, JSON.stringify(updated));
    } catch (error) {
      console.error('Error saving local playtime:', error);
    }
  }
}

export default LauncherService; 