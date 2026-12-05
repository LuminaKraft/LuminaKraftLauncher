import { createContext, useContext, useReducer, useEffect, useLayoutEffect, useMemo, ReactNode, useState, useRef } from 'react';
import { useTranslation } from 'react-i18next';
import type {
  ModpacksData,
  ModpackState,
  UserSettings,
  ProgressInfo,
  FailedMod,
  ModpackStatus,
  MicrosoftAccount
} from '../types/launcher';
import { IntegrityError } from '../services/IntegrityError';
import { IntegrityErrorModal } from '../components/Modpacks/IntegrityErrorModal';
import { invoke } from '@tauri-apps/api/core';
import toast from 'react-hot-toast';
import { reduceModpackProgress } from '../utils/progressEta';
import { shouldApplyDiskState } from '../utils/modpackStateRefresh';

// Define LauncherState here since it is missing from types
interface LauncherState {
  modpacksData: ModpacksData | null;
  modpackStates: { [id: string]: ModpackState };
  userSettings: UserSettings;
  currentLanguage: string;
  isLoading: boolean;
  /** True once startup finishes: catalog loaded (fresh or from cache) or failed. Opens the boot curtain. */
  bootReady: boolean;
  error: string | null;
  isOnline: boolean;
  userPermissions: UserPermissions | null;
}

// User permissions cached at app level for fast access across all pages
interface UserPermissions {
  canManage: boolean;
  role: 'admin' | 'partner' | 'user' | null;
  partnerName?: string;
  hasDiscord: boolean;
  isDiscordMember: boolean;
  lastFetched: number;
}
import { CATALOG_CHANGED_EVENT, CATALOG_UPDATED_EVENT } from '../services/catalogEvents';
import { watchCatalog } from '../services/catalogSync';
import { createCoalescer } from '../utils/coalesce';
import LauncherService from '../services/launcherService';
import { FailedModsDialog } from '../components/FailedModsDialog';
import AuthService from '../services/authService';
import { ModpackManagementService } from '../services/modpackManagementService';
import { listen } from '@tauri-apps/api/event';
import { supabase, getUserProfile } from '../services/supabaseClient';
import RateLimitDialog from '../components/RateLimitDialog';
import { KnownErrorModal } from '../components/KnownErrorModal';
import { updateService } from '../services/updateService';
import { translateInstallPolicyError } from '../utils/backendMessages';
import { matchKnownError, initKnownErrors, type KnownError } from '../utils/knownErrors';
import { showMenuPresence, showPlayingPresence, clearPresence, playingNameFor } from '../services/discordPresence';
import { shouldRunPeriodicRefresh } from '../utils/periodicRefresh';
import { listenJvmProfileFallback, turnOffInstanceJvmProfile } from '../utils/jvmProfile';
import { createProgressThrottle } from '../utils/progressThrottle';
import { listenWorldBackupFailed } from '../utils/worldBackups';
import { listenJavaRuntimeFailed } from '../utils/javaRuntime';
import { canRunWithoutCatalog, importedModpackId, importedModpackName, readModpackManifest } from '../utils/importedModpack';

interface LauncherContextType {
  modpacksData: ModpacksData | null;
  modpackStates: { [id: string]: ModpackState };
  userSettings: UserSettings;
  currentLanguage: string;
  isLoading: boolean;
  bootReady: boolean;
  error: string | null;
  isAuthenticating: boolean;
  hasActiveOperations: boolean;
  setIsAuthenticating: (_value: boolean) => void;
  updateUserSettings: (_settings: Partial<UserSettings>) => Promise<void>;
  refreshData: () => Promise<void>;
  installModpack: (_id: string) => Promise<boolean>;
  installModpackFromZip: (_filePath: string) => Promise<void>;
  updateModpack: (_id: string) => Promise<boolean>;
  launchModpack: (_id: string) => Promise<boolean>;
  repairModpack: (_id: string) => Promise<boolean>;
  reinstallModpack: (_id: string) => Promise<boolean>;
  stopInstance: (_id: string) => Promise<boolean>;
  changeLanguage: (_language: string) => Promise<void>;
  removeModpack: (_id: string) => Promise<void>;
  installModpackVersion: (_id: string, _versionData: any) => Promise<boolean>;
  showUsernameDialog: boolean;
  setShowUsernameDialog: (_value: boolean) => void;
  isOnline: boolean;
  userPermissions: UserPermissions | null;
  refreshPermissions: () => Promise<void>;
}

/** Functions exposed by the context; their identity never changes (see LauncherActionsContext). */
type LauncherActions = Pick<LauncherContextType,
  | 'updateUserSettings' | 'refreshData' | 'installModpack' | 'installModpackFromZip' | 'updateModpack'
  | 'launchModpack' | 'repairModpack' | 'reinstallModpack' | 'stopInstance' | 'changeLanguage'
  | 'removeModpack' | 'installModpackVersion' | 'refreshPermissions'>;

type LauncherAction =
  | { type: 'SET_LOADING'; payload: boolean }
  | { type: 'SET_ERROR'; payload: string | null }
  | { type: 'BOOT_READY' }
  | { type: 'SET_MODPACKS_DATA'; payload: ModpacksData }
  | { type: 'SET_LANGUAGE'; payload: string }
  | { type: 'SET_USER_SETTINGS'; payload: UserSettings }
  | { type: 'SET_MODPACK_STATE'; payload: { id: string; state: ModpackState } }
  | { type: 'SYNC_MODPACK_STATE'; payload: { id: string; state: ModpackState } }
  | { type: 'UPDATE_MODPACK_PROGRESS'; payload: { id: string; progress: ProgressInfo } }
  | { type: 'SET_ONLINE'; payload: boolean }
  | { type: 'SET_USER_PERMISSIONS'; payload: UserPermissions | null };

// Load settings synchronously from launcherService to ensure onboardingCompleted 
// and other persisted settings are available immediately on app start
const launcherService = LauncherService.getInstance();
const loadedSettings = launcherService.getUserSettings();

const initialState: LauncherState = {
  modpacksData: null,
  modpackStates: {},
  userSettings: loadedSettings, // Use loaded settings instead of defaultSettings
  currentLanguage: loadedSettings.language || 'en',
  isLoading: false,
  bootReady: false,
  error: null,
  isOnline: navigator.onLine,
  userPermissions: null,
};

function launcherReducer(state: LauncherState, action: LauncherAction): LauncherState {
  switch (action.type) {
    case 'SET_LOADING':
      return { ...state, isLoading: action.payload };
    case 'SET_ERROR':
      return { ...state, error: action.payload, isLoading: false };
    case 'BOOT_READY':
      return state.bootReady ? state : { ...state, bootReady: true };
    case 'SET_ONLINE':
      return { ...state, isOnline: action.payload };
    case 'SET_MODPACKS_DATA':
      return { ...state, modpacksData: action.payload, isLoading: false };
    case 'SET_LANGUAGE':
      return { ...state, currentLanguage: action.payload };
    case 'SET_USER_SETTINGS':
      return { ...state, userSettings: action.payload };
    case 'SET_MODPACK_STATE':
      return {
        ...state,
        modpackStates: {
          ...state.modpackStates,
          [action.payload.id]: action.payload.state,
        },
      };
    case 'SYNC_MODPACK_STATE':
      // Decided here because the reducer sees the latest status; the caller may not
      if (!shouldApplyDiskState(state.modpackStates[action.payload.id]?.status)) return state;
      return {
        ...state,
        modpackStates: {
          ...state.modpackStates,
          [action.payload.id]: action.payload.state,
        },
      };
    case 'UPDATE_MODPACK_PROGRESS': {
      const { progress, progressHistory, lastEtaSeconds, phase } = reduceModpackProgress(
        state.modpackStates[action.payload.id],
        action.payload.progress,
        Date.now(),
      );
      return {
        ...state,
        modpackStates: {
          ...state.modpackStates,
          [action.payload.id]: {
            ...state.modpackStates[action.payload.id],
            progress,
            progressHistory,
            lastEtaSeconds,
            phase,
          },
        },
      };
    }
    case 'SET_USER_PERMISSIONS':
      return { ...state, userPermissions: action.payload };
    default:
      return state;
  }
}

const LauncherContext = createContext<LauncherContextType | undefined>(undefined);
// Only the actions: components that just trigger installs/launches subscribe here and
// are not re-rendered by every progress update
const LauncherActionsContext = createContext<LauncherActions | undefined>(undefined);

// Helper function to create a complete ModpackState object
const createModpackState = (
  status: ModpackStatus,
  overrides: Partial<ModpackState> = {}
): ModpackState => {
  const defaultProgress: ProgressInfo = {
    percentage: 0,
    downloaded: 0,
    total: 0,
    speed: 0,
    currentFile: '',
    downloadSpeed: '',
    eta: '',
    step: '',
    generalMessage: '',
    detailMessage: ''
  };

  return {
    installed: ['installed', 'outdated'].includes(status),
    downloading: ['installing', 'updating', 'launching'].includes(status),
    progress: defaultProgress,
    status,
    ...overrides
  };
};

export function LauncherProvider({ children }: { children: ReactNode }) {
  const [state, dispatch] = useReducer(launcherReducer, initialState);
  const [failedMods, setFailedMods] = useState<FailedMod[]>([]);
  const [showFailedModsDialog, setShowFailedModsDialog] = useState(false);
  const [failedModsModpackId, setFailedModsModpackId] = useState<string | undefined>(undefined);
  const [isAuthenticating, setIsAuthenticating] = useState(false);
  const [showUsernameDialog, setShowUsernameDialog] = useState(false);
  const [rateLimitDialog, setRateLimitDialog] = useState<{
    isOpen: boolean;
    errorCode: string;
    limit: number;
    resetAt: string;
  }>({ isOpen: false, errorCode: '', limit: 0, resetAt: '' });
  const [integrityErrorDialog, setIntegrityErrorDialog] = useState<{
    isOpen: boolean;
    modpackId: string;
    issues: string[];
    modpackName?: string;
    title?: string;
  }>({ isOpen: false, modpackId: '', issues: [] });
  const [knownErrorDialog, setKnownErrorDialog] = useState<{
    isOpen: boolean;
    modpackId: string;
    knownError: KnownError | null;
    originalError: string;
    /** Extra fix button shown in the dialog */
    action?: 'jvm_profile_off';
  }>({ isOpen: false, modpackId: '', knownError: null, originalError: '' });
  const refreshDataRef = useRef<(() => Promise<void>) | null>(null);
  const launcherService = LauncherService.getInstance();
  const { i18n, t } = useTranslation();

  // Load user configuration on initialization
  useEffect(() => {
    const initializeApp = async () => {
      try {
        // The catalog does not depend on the credential store or the language setup, so it
        // starts now and overlaps with them. Its language comes from the settings already
        // read from localStorage. It never rejects: refreshData handles its own errors.
        const catalogLoad = refreshData(0, true);
        // Microsoft tokens live in the OS credential store: load them before anything uses them
        await launcherService.loadSecureSettings();
        // First start: size the default RAM to this PC before the settings are shown
        await launcherService.applyAutomaticRamDefault();
        const settings = launcherService.getUserSettings();
        const authService = AuthService.getInstance();

        dispatch({ type: 'SET_USER_SETTINGS', payload: settings });
        dispatch({ type: 'SET_LANGUAGE', payload: settings.language });

        // Synchronize language with react-i18next
        await i18n.changeLanguage(settings.language);

        // Pre-load known errors from remote (for error modal)
        initKnownErrors().catch(err => console.warn('Failed to init known errors:', err));

        // If user has Microsoft account, set it in modpack management service (for Minecraft launching)
        if (settings.authMethod === 'microsoft' && settings.microsoftAccount) {
          // Set Microsoft account in modpack management service
          ModpackManagementService.getInstance().setMicrosoftAccount(settings.microsoftAccount);
        }

        // Cache is used if valid (TTL-based); wait for the load that started above
        await catalogLoad;

        // Then sync Discord roles if needed (last sync > 6 hours ago). It used to run
        // before the catalog and delayed the first screen; the sync emits a profile
        // update when done, so the UI picks up new roles by itself.
        authService.shouldSyncDiscordRoles()
          .then(shouldSync => {
            if (!shouldSync) return;
            return authService.syncDiscordRoles();
          })
          .catch(err => console.warn('Discord role sync failed:', err));
      } catch (error) {
        console.error('Error initializing app:', error);
        dispatch({ type: 'SET_ERROR', payload: 'Error initializing application' });
      } finally {
        dispatch({ type: 'BOOT_READY' });
      }
    };

    initializeApp();
  }, []);

  // Listen for online/offline status
  useEffect(() => {
    const handleOnline = () => {
      dispatch({ type: 'SET_ONLINE', payload: true });
      // Back online: reload what failed or was never fetched, so the user doesn't have to hit retry
      refreshDataRef.current?.().catch((error) => {
        console.error('Failed to refresh data after reconnecting:', error);
      });
    };
    const handleOffline = () => dispatch({ type: 'SET_ONLINE', payload: false });

    window.addEventListener('online', handleOnline);
    window.addEventListener('offline', handleOffline);

    return () => {
      window.removeEventListener('online', handleOnline);
      window.removeEventListener('offline', handleOffline);
    };
  }, []);

  // Helper to refresh user profile from Supabase and update local settings
  const refreshUserProfile = async () => {
    try {
      const profile = await getUserProfile() as any;
      if (profile) {
        // Map profile to DiscordAccount
        const discordAccount: any = {
          id: profile.discord_id || '',
          username: profile.discord_username || '',
          globalName: profile.discord_global_name || null,
          discriminator: undefined,
          avatar: profile.discord_avatar,
          isMember: profile.is_discord_member || false,
          hasPartnerRole: profile.has_partner_role || false,
          partnerId: profile.partner_id,
          roles: profile.discord_roles || [],
          lastSync: profile.last_discord_sync
        };

        // Update userSettings with new Discord info
        // IMPORTANT: Use launcherService.getUserSettings() to get the LATEST saved settings
        // This avoids stale closure issues where state.userSettings might be outdated
        const currentSettings = launcherService.getUserSettings();
        const existingClientToken = currentSettings.clientToken;

        const newSettings = {
          ...currentSettings, // Use fresh settings, not potentially stale state
          clientToken: existingClientToken, // Ensure clientToken is never lost
          discordAccount: discordAccount
        };

        // Save to local storage via service
        launcherService.saveUserSettings(newSettings);

        // Update state
        dispatch({ type: 'SET_USER_SETTINGS', payload: newSettings });
      }
    } catch (error) {
      console.error('Error refreshing user profile:', error);
    }
  };

  // Refresh user permissions (canManage, role, Discord status)
  // Called on app load and after auth changes
  const refreshPermissions = async () => {
    try {
      const authService = AuthService.getInstance();
      const modpackMgmt = ModpackManagementService.getInstance();

      // Fetch permissions and Discord status in parallel
      const [permissionResult, discordResult] = await Promise.all([
        modpackMgmt.canManageModpacks(),
        authService.getDiscordAccount()
      ]);

      const permissions: UserPermissions = {
        canManage: permissionResult.canManage,
        role: permissionResult.role,
        partnerName: permissionResult.partnerName,
        hasDiscord: !!discordResult,
        isDiscordMember: discordResult?.isMember || false,
        lastFetched: Date.now()
      };

      dispatch({ type: 'SET_USER_PERMISSIONS', payload: permissions });
    } catch (error) {
      console.error('Error refreshing permissions:', error);
      // Set null permissions on error (will show as not authenticated)
      dispatch({ type: 'SET_USER_PERMISSIONS', payload: null });
    }
  };

  // Listen for profile updates (e.g. after Discord sync)
  useEffect(() => {
    const handleProfileUpdate = () => {
      setIsAuthenticating(false);
      refreshUserProfile();
      // Cleared here, right before reading: a listener inside the service would run too late
      ModpackManagementService.getInstance().clearCache();
      refreshPermissions(); // Also refresh permissions when profile updates
    };

    window.addEventListener('luminakraft:profile-updated', handleProfileUpdate);

    // Also refresh on mount if we might have a session
    refreshUserProfile();
    refreshPermissions(); // Load initial permissions

    return () => {
      window.removeEventListener('luminakraft:profile-updated', handleProfileUpdate);
    };
  }, []);

  // Load local modpack states immediately on mount
  useEffect(() => {
    loadModpackStates().catch(error => {
      console.error('Error loading initial modpack states:', error);
    });
  }, []);

  // Load modpack states when data is loaded
  useEffect(() => {
    if (state.modpacksData) {
      loadModpackStates().catch(error => {
        console.error('Error loading modpack states:', error);
      });
    }
  }, [state.modpacksData]);

  // ---------------------------------------------------------------------------
  // Periodic data refresh (every 5 minutes) - uses stale-while-revalidate pattern
  // ---------------------------------------------------------------------------
  // Eclipse Temurin could not be downloaded: the standard Java keeps working; tell once per session
  useEffect(() => {
    const unlisten = listenJavaRuntimeFailed(() => {
      toast.error(t('settings.javaRuntime.failed'));
    });
    return () => {
      void unlisten.then((fn) => fn()).catch(() => {});
    };
  }, [t]);

  // The world backup before an update/reinstall failed: the install went on, tell the player
  useEffect(() => {
    const unlisten = listenWorldBackupFailed((_modpackId, errorKey) => {
      toast.error(`${t('worldBackups.failed')} ${t(errorKey)}`, { duration: 8000 });
    });
    return () => {
      void unlisten.then((fn) => fn()).catch(() => {});
    };
  }, [t]);

  const periodicRefreshSkippedRef = useRef(false);
  useEffect(() => {
    // Set up interval to refresh data every 5 minutes
    // The cache TTL handles staleness - no need to clear cache
    const refreshInterval = setInterval(() => {
      if (!shouldRunPeriodicRefresh(playingCountRef.current, document.visibilityState)) {
        // Playing or hidden: skip; if a game is running, it refreshes when the last one closes
        periodicRefreshSkippedRef.current = true;
        return;
      }
      periodicRefreshSkippedRef.current = false;
      refreshData().catch(error => {
        console.error('Error in periodic data refresh:', error);
      });
    }, 5 * 60 * 1000); // 5 minutes

    return () => {
      clearInterval(refreshInterval);
    };
  }, []);

  // ---------------------------------------------------------------------------
  // Automatic Microsoft token refresh
  // ---------------------------------------------------------------------------
  useEffect(() => {
    const { authMethod, microsoftAccount } = state.userSettings;

    // Only handle automatic refresh for Microsoft accounts
    if (authMethod !== 'microsoft' || !microsoftAccount) {
      return;
    }

    const authService = AuthService.getInstance();

    // Helper that performs the refresh call and updates settings
    const doRefresh = async () => {
      // Read the token when the timer fires: the effect may have run before the tokens
      // came back from the OS credential store, when it was still ''
      const refreshToken = launcherService.getUserSettings().microsoftAccount?.refreshToken;
      if (!refreshToken) return;
      try {
        const refreshedAccount = await authService.refreshMicrosoftToken(refreshToken);
        if (refreshedAccount) {
          // Persist the new tokens and expiration
          updateUserSettings({
            authMethod: 'microsoft',
            microsoftAccount: refreshedAccount,
            username: refreshedAccount.username,
          });
        }
      } catch (error) {
        console.error('Automatic Microsoft token refresh failed:', error);
      }
    };

    // Determine when to refresh (2 minutes before expiration)
    const nowSec = Math.floor(Date.now() / 1000);
    const bufferSec = 120;
    const secsUntilExpiry = microsoftAccount.exp - nowSec;
    const secsUntilRefresh = Math.max(0, secsUntilExpiry - bufferSec);

    // If already expired (or about to), refresh immediately; else schedule
    if (secsUntilRefresh === 0) {
      void doRefresh();
      return; // Effect cleanup will be handled on re-render after state update
    }

    const timeoutId = setTimeout(() => {
      void doRefresh();
    }, secsUntilRefresh * 1000);

    // Cleanup when component unmounts or dependencies change
    return () => {
      clearTimeout(timeoutId);
    };
    // refreshToken: run again once the tokens load from the credential store
  }, [state.userSettings.authMethod, state.userSettings.microsoftAccount?.exp, state.userSettings.microsoftAccount?.refreshToken]);

  // Discord Rich Presence: "In the menu" while idle (the launch flow switches it to playing)
  const playingCountRef = useRef(0);
  useEffect(() => {
    if (state.userSettings.discordRichPresence === false) {
      clearPresence();
    } else if (playingCountRef.current === 0) {
      showMenuPresence();
    }
  }, [state.userSettings.discordRichPresence]);

  // ---------------------------------------------------------------------------
  // Listen for Microsoft token refresh events from backend
  // ---------------------------------------------------------------------------
  useEffect(() => {
    const setupTokenRefreshListener = async () => {
      try {
        const unlisten = await listen<MicrosoftAccount>('microsoft-token-refreshed', (event) => {
          const refreshedAccount = event.payload;

          // Update user settings with the new token
          updateUserSettings({
            authMethod: 'microsoft',
            microsoftAccount: refreshedAccount,
            username: refreshedAccount.username,
          });

        });

        // Return cleanup function
        return unlisten;
      } catch (error) {
        console.error('Failed to setup Microsoft token refresh listener:', error);
        return null;
      }
    };

    const cleanupPromise = setupTokenRefreshListener();

    // Cleanup on unmount
    return () => {
      cleanupPromise.then(cleanup => {
        if (cleanup) {
          cleanup();
        }
      });
    };
  }, []); // Empty dependency array since this should only run once

  // Listen for cache clear events from anywhere in the app
  useEffect(() => {
    const handleCacheCleared = () => {
      if (refreshDataRef.current) {
        refreshDataRef.current();
      }
    };

    window.addEventListener('luminakraft:cache-cleared', handleCacheCleared);

    return () => {
      window.removeEventListener('luminakraft:cache-cleared', handleCacheCleared);
    };
  }, []); // Empty dependency array - only register once at mount

  // The catalog was refreshed behind a stale copy: show the new one (no network)
  useEffect(() => {
    const handleCatalogUpdated = () => {
      const snapshot = launcherService.getModpacksSnapshot();
      if (snapshot) {
        dispatch({ type: 'SET_MODPACKS_DATA', payload: snapshot });
      }
    };
    window.addEventListener(CATALOG_UPDATED_EVENT, handleCatalogUpdated);
    return () => window.removeEventListener(CATALOG_UPDATED_EVENT, handleCatalogUpdated);
  }, []);

  // The catalog changed (a write from here, a Realtime broadcast or the probe): reload it
  useEffect(() => {
    const canRun = () => shouldRunPeriodicRefresh(playingCountRef.current, document.visibilityState);
    // A save is several writes, and the broadcast topic is public: group and space the reloads
    const reload = createCoalescer(() => {
      if (!canRun()) {
        periodicRefreshSkippedRef.current = true;
        return;
      }
      refreshDataRef.current?.();
    }, 800, 5000);
    const handleCatalogChanged = () => {
      launcherService.invalidateCatalog();
      ModpackManagementService.getInstance().invalidateUserModpacks();
      reload.signal();
    };
    window.addEventListener(CATALOG_CHANGED_EVENT, handleCatalogChanged);
    const stopWatching = watchCatalog(canRun);
    return () => {
      window.removeEventListener(CATALOG_CHANGED_EVENT, handleCatalogChanged);
      stopWatching();
      reload.cancel();
    };
  }, []);

  // Revalidate when the user comes back to the launcher (at most every 30 s)
  useEffect(() => {
    let last = Date.now();
    const revalidate = () => {
      if (!shouldRunPeriodicRefresh(playingCountRef.current, document.visibilityState)) return;
      // A change that arrived while hidden does not wait for the throttle
      if (!periodicRefreshSkippedRef.current && Date.now() - last < 30_000) return;
      periodicRefreshSkippedRef.current = false;
      last = Date.now();
      refreshDataRef.current?.();
    };
    window.addEventListener('focus', revalidate);
    document.addEventListener('visibilitychange', revalidate);
    return () => {
      window.removeEventListener('focus', revalidate);
      document.removeEventListener('visibilitychange', revalidate);
    };
  }, []);

  // Listen for Supabase auth changes (Sign Out)
  useEffect(() => {
    const {
      data: {
        subscription
      }
    } = supabase.auth.onAuthStateChange((event) => {
      if (event === 'SIGNED_OUT') {
        updateUserSettings({
          discordAccount: undefined,
        });
        // What the previous account was allowed to do ends with its session
        dispatch({ type: 'SET_USER_PERMISSIONS', payload: null });
      }
    });

    return () => {
      subscription.unsubscribe();
    };
  }, []);

  // Only the newest load may reach the screen: an older, slower answer would undo it
  const catalogLoadRef = useRef(0);

  /** `initial` shows the saved catalog at once; every later call asks the server again */
  const refreshData = async (retryCount = 0, initial = false) => {
    const load = ++catalogLoadRef.current;
    if (!initial) launcherService.invalidateCatalog();
    // With a saved catalog the screen already has something to show: no spinner
    if (!launcherService.hasCachedModpacks()) {
      dispatch({
        type: 'SET_LOADING',
        payload: true
      });
    }
    dispatch({
      type: 'SET_ERROR',
      payload: null
    });

    try {
      // Load modpacks data
      const modpacksData = await launcherService.fetchModpacksData({ allowStale: initial });
      if (load !== catalogLoadRef.current) return;
      dispatch({
        type: 'SET_MODPACKS_DATA',
        payload: modpacksData
      });
      // Pages that read the database themselves reload on this
      if (!initial) window.dispatchEvent(new CustomEvent(CATALOG_UPDATED_EVENT));
      dispatch({
        type: 'SET_LOADING',
        payload: false
      });
    } catch (error) {
      console.error('Error loading modpacks data:', error);
      // Retry logic for startup (max 2 retries)
      if (retryCount < 2) {
        setTimeout(() => {
          refreshData(retryCount + 1, initial);
        }, 2000); // Wait 2 seconds before retry
        return;
      }
      dispatch({
        type: 'SET_ERROR',
        payload: 'Error loading modpacks data'
      });
    } finally {
      if (retryCount >= 2) {
        dispatch({
          type: 'SET_LOADING',
          payload: false
        });
      }
    }
  };

  // A status read from disk. Never applied over a card another action is working on
  const syncModpackState = (id: string, modpackState: ModpackState) => {
    if (busyModpacksRef.current.has(id) || backgroundInstallsRef.current.has(id)) return;
    dispatch({ type: 'SYNC_MODPACK_STATE', payload: { id, state: modpackState } });
  };

  const loadModpackStates = async () => {
    // 1. Load local modpacks that are not in server data (or if server data not loaded yet)
    try {
      const localModpacksJson = await invoke<string>('get_local_modpacks');
      const localModpacks: { id: string }[] = JSON.parse(localModpacksJson);
      const serverModpackIds = new Set(state.modpacksData?.modpacks.map(m => m.id) || []);

      for (const localModpack of localModpacks) {
        // If server data is not yet loaded, we treat all local modpacks as "installed"
        // If server data IS loaded, we only add if not already handled by server data loop
        if (!state.modpacksData || !serverModpackIds.has(localModpack.id)) {
          syncModpackState(localModpack.id, createModpackState('installed'));
        }
      }
    } catch (error) {
      console.error('Error loading local modpacks state:', error);
    }

    if (!state.modpacksData) return;

    // 2. Load/Update states for server modpacks IN PARALLEL.
    // Previously sequential awaits caused N IPC round-trips back-to-back.
    await Promise.all(
      state.modpacksData.modpacks.map(async (modpack) => {
        try {
          const status = await launcherService.getModpackStatus(modpack.id);
          syncModpackState(modpack.id, createModpackState(status));
        } catch (error) {
          console.error(`Error loading state for modpack ${modpack.id}:`, error);
          syncModpackState(modpack.id, createModpackState('error', { error: 'Error loading state' }));
        }
      })
    );
  };

  const updateUserSettings = async (settings: Partial<UserSettings>) => {
    // Start from the service's settings, not from `state`: listeners registered once
    // (token refresh, sign-out) hold the state of the first render, and saving that
    // copy undid every setting changed since the launcher opened
    const current = launcherService.getUserSettings();
    // IMPORTANT: Ensure clientToken is preserved - it's critical for rate limiting
    const existingClientToken = current.clientToken || state.userSettings.clientToken;
    const newSettings = {
      ...current,
      ...settings,
      clientToken: existingClientToken // Always preserve clientToken
    };
    launcherService.saveUserSettings(newSettings); // Save FULL settings, not partial
    dispatch({
      type: 'SET_USER_SETTINGS',
      payload: newSettings
    });

    // If username changed and user is authenticated, sync with Supabase
    if (settings.username && settings.username !== current.username) {
      if (current.authMethod === 'microsoft' || current.authMethod === 'discord' || current.authMethod === 'both') {
        const authService = AuthService.getInstance();
        await authService.updateMinecraftUsername(settings.username);
      }
    }
  };

  const changeLanguage = async (language: string) => {
    try {
      await i18n.changeLanguage(language);
      dispatch({
        type: 'SET_LANGUAGE',
        payload: language
      });
      updateUserSettings({
        language
      });

      // Clear cache completely to force reload of all data
      launcherService.clearCache();
      dispatch({
        type: 'SET_LOADING',
        payload: true
      });
      dispatch({
        type: 'SET_ERROR',
        payload: null
      });
      try {
        const modpacksData = await launcherService.fetchModpacksData();
        dispatch({
          type: 'SET_MODPACKS_DATA',
          payload: modpacksData
        });
        if (modpacksData) {
          for (const modpack of modpacksData.modpacks) {
            try {
              const status = await launcherService.getModpackStatus(modpack.id);
              syncModpackState(modpack.id, createModpackState(status));
            } catch (modpackError) {
              console.warn(`Error loading data for modpack ${modpack.id}:`, modpackError);
              syncModpackState(modpack.id, createModpackState('error', { error: 'Error loading modpack data' }));
            }
          }
        }
      } catch (dataError) {
        console.error('Error reloading data after language change:', dataError);
        dispatch({
          type: 'SET_ERROR',
          payload: 'Error loading data in new language'
        });
      } finally {
        dispatch({
          type: 'SET_LOADING',
          payload: false
        });
      }
    } catch (error) {
      console.error('Error changing language:', error);
      dispatch({
        type: 'SET_LOADING',
        payload: false
      });
      throw error;
    }
  };

  const installModpackVersion = async (id: string, versionData: any): Promise<boolean> => {
    // Same guard as the other actions: never while the game is open (Windows locks the
    // jars) or while another action on this modpack runs
    const status = state.modpackStates[id]?.status;
    if (busyModpacksRef.current.has(id) || backgroundInstallsRef.current.has(id)
      || status === 'running' || status === 'launching' || status === 'stopping' || status === 'removing') {
      console.warn(`⏳ Ignoring version change for ${id}: the modpack is busy (${status})`);
      return false;
    }
    busyModpacksRef.current.add(id);
    try {
      return await changeModpackVersion(id, versionData);
    } finally {
      busyModpacksRef.current.delete(id);
    }
  };

  const changeModpackVersion = async (id: string, versionData: any): Promise<boolean> => {
    const progressThrottle = createProgressThrottle<ProgressInfo>((progress) => {
      dispatch({
        type: 'UPDATE_MODPACK_PROGRESS',
        payload: {
          id,
          progress
        }
      });
    });
    try {
      // Create a temporary modpack ID for checking rate limits of the correct modpack
      const rateLimitCheck = await launcherService.checkDownloadRateLimit(id, state.userSettings.clientToken);
      if (!rateLimitCheck.allowed) {
        setRateLimitDialog({
          isOpen: true,
          errorCode: rateLimitCheck.errorCode || 'LIMIT_EXCEEDED',
          limit: rateLimitCheck.limit,
          resetAt: rateLimitCheck.resetAt
        });
        return false;
      }

      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id: id,
          state: createModpackState('installing')
        }
      });

      await launcherService.installModpackVersion(id, versionData, progressThrottle.push);
      progressThrottle.cancel();

      // An accepted version installation succeeds even while the catalog was not refreshed.
      const current = await launcherService.getModpackStatus(id).catch(() => 'installed' as const);
      const status = current === 'not_installed' || current === 'error' ? 'installed' : current;
      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id,
          state: createModpackState(status)
        }
      });

      return true;
    } catch (error) {
      progressThrottle.cancel();
      const message = error instanceof Error ? error.message : String(error);
      if (message.includes('INSTALL_CANCELLED') || message.includes('INSTALL_IN_PROGRESS')) {
        // Cancelled by the player, or another install of it is running: not an error state
        if (message.includes('INSTALL_CANCELLED')) toast(t('modpacks.installCancelled'));
        const current = await launcherService.getModpackStatus(id).catch(() => 'not_installed' as const);
        dispatch({ type: 'SET_MODPACK_STATE', payload: { id, state: createModpackState(current) } });
        return false;
      }
      console.error('Error installing modpack version:', error);
      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id,
          state: createModpackState('error', {
            error: message || 'Error installing version'
          })
        }
      });
      return false;
    }
  };

  // Modpacks with an action in flight. A ref (not state) so it is updated synchronously:
  // the busy status is only dispatched after the rate-limit await, so a double click
  // used to start two installs writing to the same temp ZIP and mods/ folder.
  const busyModpacksRef = useRef<Set<string>>(new Set());
  // Installs keep running after the action returns (they run in the background)
  const backgroundInstallsRef = useRef<Set<string>>(new Set());

  // Don't let a launcher auto-update restart the app in the middle of an install, an
  // import, a version change or a game (closing it loses the playtime and crash tracking)
  useEffect(() => {
    updateService.setBusyChecker(() =>
      busyModpacksRef.current.size > 0 || backgroundInstallsRef.current.size > 0 || playingCountRef.current > 0);
    return () => updateService.setBusyChecker(() => false);
  }, []);

  /**
   * Show the friendly "known error" dialog (translated title + steps) for an action error.
   * Each action catches its own errors, so without this the player only ever saw raw
   * backend text like "Failed to read chunk: error decoding response body".
   * Returns true when a dialog was shown.
   */
  const presentActionError = (modpackId: string, err: unknown): boolean => {
    const policyError = translateInstallPolicyError(err, t);
    if (policyError) {
      toast.error(policyError);
      return true;
    }
    const message = err instanceof Error ? err.message : String(err);
    if (message.includes('LAUNCH_CANCELLED')) {
      // Stop pressed before the game started: nothing went wrong
      return true;
    }
    if (message.includes('INSTALL_CANCELLED')) {
      // The player pressed Cancel: not an error
      toast(t('modpacks.installCancelled'));
      return true;
    }
    const knownError = matchKnownError(message);
    if (!knownError) return false;
    setKnownErrorDialog({ isOpen: true, modpackId, knownError, originalError: message });
    return true;
  };

  const performModpackAction = async (
    action: 'install' | 'update' | 'launch' | 'repair' | 'reinstall' | 'stop',
    modpackId: string
  ): Promise<boolean> => {
    if (action === 'stop') {
      return runModpackAction(action, modpackId);
    }
    if (busyModpacksRef.current.has(modpackId) || backgroundInstallsRef.current.has(modpackId)) {
      console.warn(`⏳ Ignoring ${action} for ${modpackId}: another action is already running`);
      return false;
    }
    busyModpacksRef.current.add(modpackId);
    try {
      return await runModpackAction(action, modpackId);
    } finally {
      busyModpacksRef.current.delete(modpackId);
    }
  };

  const runModpackAction = async (
    action: 'install' | 'update' | 'launch' | 'repair' | 'reinstall' | 'stop',
    modpackId: string
  ): Promise<boolean> => {
    const modpack = state.modpacksData?.modpacks.find((m: {
      id: string
    }) => m.id === modpackId);

    // Some actions work from the installed instance alone (e.g. a modpack imported
    // from a file, which is never in the catalog)
    if (!modpack && !canRunWithoutCatalog(action)) {
      throw new Error('MODPACK_DATA_MISSING: modpack not found in the catalog');
    }

    // Verificar si el modpack requiere ZIP (no es vanilla/paper)
    // Only check for actions that need download from catalog (not reinstall - reads from instance metadata)
    if (modpack && !modpack.urlModpackZip && (action === 'install' || action === 'update')) {
      if (modpack.ip) {
        // Vanilla/Paper server: there is nothing to install, the player joins it from Minecraft
        throw new Error(`SERVER_ONLY: ${modpack.modloader} server at ${modpack.ip}`);
      } else {
        // Check if it's a community modpack that might not have been fully configured
        console.error('Modpack missing urlModpackZip:', {
          id: modpack.id,
          name: modpack.name,
          category: modpack.category,
          modpack
        });
        if (modpack.category === 'community') {
          throw new Error('NO_DOWNLOAD_FILE: this community modpack has no file available for download yet');
        } else {
          throw new Error('NO_DOWNLOAD_FILE: this modpack has no file available for download');
        }
      }
    }

    // Check disk, Java and network before downloading anything, so the player gets the
    // reason and the fix up front instead of a download that fails half way
    if ((action === 'install' || action === 'update') && modpack) {
      const issues = await launcherService.runPreflight(modpack.urlModpackZip ? [modpack.urlModpackZip] : []);
      if (issues.length > 0) {
        const issue = issues[0];
        const knownError = matchKnownError(`preflight:${issue.code}`);
        if (knownError) {
          const lang = (i18n.language?.startsWith('es') ? 'es' : 'en') as 'es' | 'en';
          // Fill {{detail}} in the translated text with what was found
          const fill = (text: string) => text.replace('{{detail}}', issue.detail);
          setKnownErrorDialog({
            isOpen: true,
            modpackId,
            knownError: {
              ...knownError,
              [lang]: { title: knownError[lang].title, solution: fill(knownError[lang].solution) },
            },
            originalError: issues.map(i => `${i.code}: ${i.detail}`).join('\n'),
          });
          return false;
        }
      }
    }

    // Check rate limit BEFORE changing state for install action.
    // A retry after a failed first install is not a new download: counting it locked
    // players out after a couple of network errors.
    const isRetryAfterFailure = state.modpackStates[modpackId]?.failedFirstInstall === true;
    if (action === 'install' && !isRetryAfterFailure) {
      try {
        const rateLimitCheck = await launcherService.checkDownloadRateLimit(modpackId, state.userSettings.clientToken);

        if (!rateLimitCheck.allowed) {
          // Rate limit exceeded - show dialog and exit immediately without changing state
          setRateLimitDialog({
            isOpen: true,
            errorCode: rateLimitCheck.errorCode || (
              !rateLimitCheck.isAuthenticated ? 'LIMIT_EXCEEDED_ANON' :
                !rateLimitCheck.isDiscordMember ? 'LIMIT_EXCEEDED_AUTH' :
                  'LIMIT_EXCEEDED_MAX'
            ),
            limit: rateLimitCheck.limit,
            resetAt: rateLimitCheck.resetAt
          });
          return false; // Rate limit exceeded - don't proceed
        }
      } catch (error) {
        console.error('Error checking rate limit:', error);
        // Continue with installation even if rate limit check fails
      }
    }

    const actionStatus = action === 'launch' ? 'launching' :
      action === 'update' ? 'updating' :
        action === 'repair' ? 'repairing' :
          action === 'reinstall' ? 'reinstalling' :
            `${action}ing` as any;

    dispatch({
      type: 'SET_MODPACK_STATE',
      payload: {
        id: modpackId,
        state: {
          ...(state.modpackStates[modpackId] || createModpackState('not_installed')),
          status: actionStatus
        },
      },
    });

    try {
      // At most one progress re-render every 250 ms; a delayed update is dropped once the
      // action is over so it can't overwrite the final state
      const progressThrottle = createProgressThrottle<ProgressInfo>((progress) => {
        dispatch({
          type: 'UPDATE_MODPACK_PROGRESS',
          payload: { id: modpackId, progress },
        });
      }, {
        isActive: () => busyModpacksRef.current.has(modpackId) || backgroundInstallsRef.current.has(modpackId),
      });
      const onProgress = (progress: ProgressInfo) => {
        // Customize messages for repair action
        let generalMessage = translateBackendMessage(progress.generalMessage || '');
        if (action === 'repair') {
          if (generalMessage.includes('Iniciando instalación') || generalMessage.includes('Starting installation')) {
            generalMessage = 'Iniciando reparación...';
          } else if (generalMessage.includes('Instalando') || generalMessage.includes('Installing')) {
            generalMessage = generalMessage.replace('Instalando', 'Reparando').replace('Installing', 'Repairing');
          } else if (generalMessage.includes('Descargando') || generalMessage.includes('Downloading')) {
            generalMessage = generalMessage.replace('Descargando', 'Revalidando').replace('Downloading', 'Revalidating');
          }
        }

        progressThrottle.push({
          percentage: progress.percentage,
          currentFile: progress.currentFile,
          downloadSpeed: progress.downloadSpeed,
          eta: progress.eta,
          step: progress.step,
          generalMessage: generalMessage,
          detailMessage: progress.detailMessage
        });
      };

      switch (action) {
        case 'install':
          // Start install in background - don't await so we can return immediately.
          // Tracked separately because performModpackAction's busy guard is released as
          // soon as this returns, while the install keeps running.
          backgroundInstallsRef.current.add(modpackId);
          (async () => {
            try {
              const failedModsResult = await launcherService.installModpackWithFailedTracking(modpackId, onProgress);
              if (failedModsResult && failedModsResult.length > 0) {
                setFailedMods(failedModsResult);
                setFailedModsModpackId(modpackId);
                setShowFailedModsDialog(true);
              } else {
                toast.success(t('modpacks.installSuccess', { name: modpack?.name || modpackId }));
              }
              // The confirmed install remains successful if the status refresh fails.
              const newStatus = await launcherService.getModpackStatus(modpackId)
                .catch(() => 'installed' as const);
              dispatch({
                type: 'SET_MODPACK_STATE',
                payload: {
                  id: modpackId,
                  state: createModpackState(newStatus, {
                    translations: state.modpackStates[modpackId]?.translations,
                    features: state.modpackStates[modpackId]?.features,
                  }),
                },
              });
            } catch (error: any) {
              console.error('Installation failed:', error);

              // Handle download corruption specifically
              const errorMessage = error.message || String(error);
              if (errorMessage.includes('Descarga corrupta') || errorMessage.includes('SHA256 mismatch')) {
                const modpackName = state.modpacksData?.modpacks.find(m => m.id === modpackId)?.name || modpackId;
                setIntegrityErrorDialog({
                  isOpen: true,
                  modpackId,
                  issues: [t('errors.reason.corruptDownload')],
                  modpackName,
                  title: t('errors.downloadCorrupt')
                });
                // Reset state to not_installed so user can retry cleanly
                dispatch({
                  type: 'SET_MODPACK_STATE',
                  payload: {
                    id: modpackId,
                    state: createModpackState('not_installed')
                  },
                });
                return;
              }

              // A failed first install has no instance.json yet: offer "Retry installation", not Repair
              const previousState = state.modpackStates[modpackId];
              const failedFirstInstall = !previousState || previousState.status === 'not_installed' || previousState.failedFirstInstall === true;

              // Cancelled by the player: back to the state before, no error shown
              if (errorMessage.includes('INSTALL_CANCELLED')) {
                const statusAfterCancel = failedFirstInstall ? 'not_installed' : await launcherService.getModpackStatus(modpackId);
                dispatch({
                  type: 'SET_MODPACK_STATE',
                  payload: { id: modpackId, state: createModpackState(statusAfterCancel) },
                });
                presentActionError(modpackId, error);
                return;
              }

              dispatch({
                type: 'SET_MODPACK_STATE',
                payload: {
                  id: modpackId,
                  state: createModpackState('error', { error: translateInstallPolicyError(error, t) ?? errorMessage, failedFirstInstall }),
                },
              });
              presentActionError(modpackId, error);
            } finally {
              backgroundInstallsRef.current.delete(modpackId);
            }
          })();
          return true; // Return immediately - install continues in background
        case 'update': {
          let updated = false;
          try {
            const updateFailedModsResult = await launcherService.updateModpack(modpackId, onProgress);
            updated = true;
            if (updateFailedModsResult && updateFailedModsResult.length > 0) {
              setFailedMods(updateFailedModsResult);
              setFailedModsModpackId(modpackId);
                setShowFailedModsDialog(true);
            } else {
              toast.success(t('modpacks.updateSuccess', { name: modpack?.name || modpackId }));
            }
          } catch (error: any) {
            console.error('Update failed:', error);
            if (!presentActionError(modpackId, error)) {
              toast.error(t('modpacks.updateFailed', { error: error.message || String(error) }));
            }
            return false;
          } finally {
            // The refresh cannot change the result of the completed operation.
            const finalStatus = await launcherService.getModpackStatus(modpackId).catch(error => {
              console.warn('Could not refresh instance status:', error);
              return updated ? 'installed' : state.modpackStates[modpackId]?.status ?? 'not_installed';
            });
            dispatch({
              type: 'SET_MODPACK_STATE',
              payload: {
                id: modpackId,
                state: createModpackState(finalStatus, {
                  translations: state.modpackStates[modpackId]?.translations,
                  features: state.modpackStates[modpackId]?.features,
                }),
              },
            });
          }
          break;
        }
        case 'launch': {
          // Check for mandatory username change
          if (state.userSettings.authMethod === 'offline' && state.userSettings.username === 'Player') {
            setShowUsernameDialog(true);
            // Reset state to installed so it doesn't get stuck in 'launching'
            dispatch({
              type: 'SET_MODPACK_STATE',
              payload: {
                id: modpackId,
                state: {
                  ...(state.modpackStates[modpackId] || createModpackState('installed')),
                  status: 'installed'
                },
              },
            });
            return false;
          }

          // -----------------------------------------------------------------
          // Setup listeners BEFORE invoking launch to avoid missing early events
          // -----------------------------------------------------------------
          const startEvent = `minecraft-started-${modpackId}`;
          const exitEvent = `minecraft-exited-${modpackId}`;

          let unlistenStart: (() => void) | null = null;
          let unlistenExit: (() => void) | null = null;
          let unlistenJvmFallback: (() => void) | null = null;
          let startTime: number | null = null;
          let activeStatusInterval: ReturnType<typeof setInterval> | null = null;

          try {
            unlistenStart = await listen(startEvent, () => {
              // Record start time
              startTime = Date.now();

              // Update state
              dispatch({
                type: 'SET_MODPACK_STATE',
                payload: {
                  id: modpackId,
                  state: {
                    ...state.modpackStates[modpackId],
                    status: 'running',
                  },
                },
              });

              playingCountRef.current += 1;
              // Read the setting now, not as it was when Play was pressed
              if (launcherService.getUserSettings().discordRichPresence !== false) {
                const playing = state.modpacksData?.modpacks.find(m => m.id === modpackId);
                playingNameFor(modpackId, playing?.name, async () =>
                  (await launcherService.getInstanceMetadata(modpackId))?.name
                ).then((name) => showPlayingPresence(name, playing?.logo));
              }

              // Get the launcher out of the way while playing; Rust brings it back on exit
              if (state.userSettings.hideToTrayOnLaunch) {
                invoke('hide_to_tray_for_game', { modpackId, showLabel: t('settings.tray.openLauncher') })
                  .catch((err) => console.error('Failed to hide to tray', err));
              }

              // Update active status immediately
              launcherService.updateActiveStatus(modpackId);

              // Update active status every 2 minutes while playing
              activeStatusInterval = setInterval(() => {
                launcherService.updateActiveStatus(modpackId);
              }, 2 * 60 * 1000); // 2 minutes
            });

            unlistenExit = await listen<{
              crashed?: boolean; exitCode?: number | null; crashReport?: string | null;
              shortSession?: boolean; cause?: string | null; causeLine?: string | null;
            }>(exitEvent, (event) => {
              // The game died on its own (not closed by the player, not Stop): explain it,
              // with the specific cause found in the crash report / latest.log when there is one
              const exitInfo = event.payload;
              if (exitInfo && typeof exitInfo === 'object' && exitInfo.crashed) {
                const knownError = (exitInfo.cause ? matchKnownError(`crash_cause:${exitInfo.cause}`) : null)
                  ?? matchKnownError('game_crashed');
                if (knownError) {
                  const details = [
                    `Exit code: ${exitInfo.exitCode ?? 'unknown'}${exitInfo.shortSession ? ' (closed while loading)' : ''}`,
                    exitInfo.causeLine ? `Log: ${exitInfo.causeLine}` : null,
                    exitInfo.crashReport ? `Crash report: ${exitInfo.crashReport}` : 'No crash report was written',
                  ].filter(Boolean).join('\n');
                  setKnownErrorDialog({ isOpen: true, modpackId, knownError, originalError: details });
                }
              }

              playingCountRef.current = Math.max(0, playingCountRef.current - 1);
              if (playingCountRef.current === 0 && launcherService.getUserSettings().discordRichPresence !== false) {
                showMenuPresence();
              }

              // Catch up on the periodic refresh that was skipped while playing
              if (playingCountRef.current === 0 && periodicRefreshSkippedRef.current) {
                periodicRefreshSkippedRef.current = false;
                refreshDataRef.current?.().catch((error) => {
                  console.error('Error refreshing data after game exit:', error);
                });
              }

              // Clear active status interval
              if (activeStatusInterval) {
                clearInterval(activeStatusInterval);
                activeStatusInterval = null;
              }

              // Calculate and save playtime
              if (startTime) {
                const endTime = Date.now();
                const hoursPlayed = (endTime - startTime) / (1000 * 60 * 60); // Convert ms to hours
                launcherService.addPlaytime(modpackId, hoursPlayed);
              }

              // Update state
              dispatch({
                type: 'SET_MODPACK_STATE',
                payload: {
                  id: modpackId,
                  state: createModpackState('installed', {
                    translations: state.modpackStates[modpackId]?.translations,
                    features: state.modpackStates[modpackId]?.features,
                  }),
                },
              });

              // Cleanup listeners once exited
              if (unlistenStart) unlistenStart();
              if (unlistenExit) unlistenExit();
              if (unlistenJvmFallback) unlistenJvmFallback();
            });

            // Java rejected the Java profile: the game still launches without it; explain once per session
            unlistenJvmFallback = await listenJvmProfileFallback(modpackId, (details) => {
              const knownError = matchKnownError('crash_cause:jvm_args');
              if (knownError) {
                setKnownErrorDialog({ isOpen: true, modpackId, knownError, originalError: details, action: 'jvm_profile_off' });
              }
            });
          } catch (err) {
            console.error('Error setting up runtime listeners', err);
          }

          // Now launch the modpack (event will be caught by listeners configured above)
          try {
            await launcherService.launchModpack(modpackId);
          } catch (err: any) {
            console.error(`Failed to launch modpack ${modpackId}:`, err);
            // The game never started: drop all its listeners, or the next launch that
            // works fires them twice (playtime counted twice, two tray hides)
            if (unlistenStart) unlistenStart();
            if (unlistenExit) unlistenExit();
            if (unlistenJvmFallback) unlistenJvmFallback();

            // A newer version was published: go back to 'outdated' so the button offers Update
            const launchErrorText = String(err?.message ?? err);
            const isOutdated = launchErrorText.includes('MODPACK_OUTDATED');

            dispatch({
              type: 'SET_MODPACK_STATE',
              payload: {
                id: modpackId,
                state: createModpackState(isOutdated ? 'outdated' : 'installed', {
                  translations: state.modpackStates[modpackId]?.translations,
                  features: state.modpackStates[modpackId]?.features,
                }),
              },
            });

            // Handle integrity errors specifically
            if (err instanceof IntegrityError || err.name === 'IntegrityError') {
              const modpackName = state.modpacksData?.modpacks.find(m => m.id === modpackId)?.name || modpackId;
              setIntegrityErrorDialog({
                isOpen: true,
                modpackId,
                issues: err.issues,
                modpackName
              });
              return false; // Indicate failure
            }

            // Expired Microsoft session, outdated modpack, network... get the friendly dialog
            if (!presentActionError(modpackId, err)) {
              toast.error(t('launcher.launchFailed', {
                error: err.message
              }));
            }
            return false; // Indicate failure
          }
          break;
        }
        case 'repair':
          // Light repair - only reinstalls Minecraft dependencies, doesn't touch mods
          try {
            const repairFailedModsResult = await launcherService.repairModpack(modpackId, onProgress);
            if (repairFailedModsResult && repairFailedModsResult.length > 0) {
              setFailedMods(repairFailedModsResult);
              setFailedModsModpackId(modpackId);
                setShowFailedModsDialog(true);
            }
          } catch (error: any) {
            console.error('Repair failed:', error);
            if (!presentActionError(modpackId, error)) {
              toast.error(t('errors.repairFailed', { error: error.message || String(error) }));
            }
            return false;
          } finally {
            const finalStatus = await launcherService.getModpackStatus(modpackId)
              .catch(() => state.modpackStates[modpackId]?.status ?? 'not_installed');
            dispatch({
              type: 'SET_MODPACK_STATE',
              payload: {
                id: modpackId,
                state: createModpackState(finalStatus, {
                  translations: state.modpackStates[modpackId]?.translations,
                  features: state.modpackStates[modpackId]?.features,
                }),
              },
            });
          }
          break;
        case 'reinstall':
          // Reinstall runs the same data-preserving publication flow.
          try {
            if (!modpack) {
              // Imported from a file: not in the catalog, so the player picks the file again.
              // Closing the picker just leaves the instance as it was.
              await launcherService.reinstallImportedModpack(modpackId, onProgress);
            } else {
              const reinstallFailedModsResult = await launcherService.reinstallModpack(modpackId, onProgress);
              if (reinstallFailedModsResult && reinstallFailedModsResult.length > 0) {
                setFailedMods(reinstallFailedModsResult);
                setFailedModsModpackId(modpackId);
                setShowFailedModsDialog(true);
              }
            }
          } catch (error: any) {
            console.error('Reinstall failed:', error);
            if (String(error?.message ?? error).includes('IMPORT_FILE_MISMATCH')) {
              toast.error(t('profileOptions.reinstall.wrongFile'));
            } else if (!presentActionError(modpackId, error)) {
              toast.error(t('errors.reinstallFailed', { error: error.message || String(error) }));
            }
            return false;
          } finally {
            const finalStatus = await launcherService.getModpackStatus(modpackId)
              .catch(() => state.modpackStates[modpackId]?.status ?? 'not_installed');
            dispatch({
              type: 'SET_MODPACK_STATE',
              payload: {
                id: modpackId,
                state: createModpackState(finalStatus, {
                  translations: state.modpackStates[modpackId]?.translations,
                  features: state.modpackStates[modpackId]?.features,
                }),
              },
            });
          }
          break;
        case 'stop':
          // Set stopping state immediately
          dispatch({
            type: 'SET_MODPACK_STATE',
            payload: {
              id: modpackId,
              state: {
                ...state.modpackStates[modpackId],
                status: 'stopping',
              },
            },
          });

          // Setup listeners for stopping/stopped events
          let unlistenStopping: (() => void) | null = null;
          let unlistenStopped: (() => void) | null = null;

          try {
            const stoppingEvent = `minecraft-stopping-${modpackId}`;
            const stoppedEvent = `minecraft-exited-${modpackId}`;

            unlistenStopping = await listen(stoppingEvent, () => {
              dispatch({
                type: 'SET_MODPACK_STATE',
                payload: {
                  id: modpackId,
                  state: {
                    ...state.modpackStates[modpackId],
                    status: 'stopping',
                  },
                },
              });
            });

            unlistenStopped = await listen(stoppedEvent, () => {
              dispatch({
                type: 'SET_MODPACK_STATE',
                payload: {
                  id: modpackId,
                  state: {
                    ...state.modpackStates[modpackId],
                    status: 'installed',
                  },
                },
              });

              // Cleanup listeners once stopped
              if (unlistenStopping) unlistenStopping();
              if (unlistenStopped) unlistenStopped();
            });
          } catch (err) {
            console.error('Error setting up stopping listeners', err);
          }

          await launcherService.stopInstance(modpackId);
          break;
      }

      // For installation / update / repair we check the final state.
      // For launch and stop, state is managed via runtime events (started / exited / stopped)
      if (action !== 'launch' && action !== 'stop') {
        const newStatus = await launcherService.getModpackStatus(modpackId);
        dispatch({
          type: 'SET_MODPACK_STATE',
          payload: {
            id: modpackId,
            state: {
              ...(state.modpackStates[modpackId] || createModpackState('not_installed')),
              status: newStatus
            },
          },
        });

        // After update, clear cache and refresh modpack metadata to get latest version info
        if (action === 'update') {
          launcherService.clearCache();
          await refreshData();
        }
      }

      return true; // Action started successfully
    } catch (error) {
      console.error(`Error ${action}ing modpack:`, error);

      // Parse specific error messages for better user experience
      let userFriendlyError = t('errors.unknown');

      let errorMessage = '';
      if (error instanceof Error) {
        errorMessage = error.message.toLowerCase();
      } else if (typeof error === 'string') {
        errorMessage = error.toLowerCase();
      } else if (error && typeof error === 'object' && 'message' in error) {
        errorMessage = String(error.message).toLowerCase();
      } else {
        errorMessage = String(error).toLowerCase();
      }

      // Outdated install: back to 'outdated' so the main button offers Update, and explain why
      if (errorMessage.includes('modpack_outdated')) { // errorMessage is lowercased above
        dispatch({
          type: 'SET_MODPACK_STATE',
          payload: {
            id: modpackId,
            state: {
              ...(state.modpackStates[modpackId] || createModpackState('outdated')),
              status: 'outdated'
            },
          },
        });
        const knownError = matchKnownError(errorMessage);
        if (knownError) {
          setKnownErrorDialog({ isOpen: true, modpackId, knownError, originalError: errorMessage });
        }
        return false;
      }

      // Check for integrity errors (anti-cheat)
      if (errorMessage.includes('verificación de integridad') || errorMessage.includes('modificaciones no autorizadas')) {
        // Parse issues from error message
        const issuesMatch = errorMessage.match(/• ([^\n]+)/g);
        const issues = issuesMatch ? issuesMatch.map(i => i.replace('• ', '')) : [t('errors.reason.modifiedFile')];

        setIntegrityErrorDialog({
          isOpen: true,
          modpackId,
          issues: issues.map(i => i.charAt(0).toUpperCase() + i.slice(1))
        });

        // Reset state to installed (not error)
        dispatch({
          type: 'SET_MODPACK_STATE',
          payload: {
            id: modpackId,
            state: {
              ...(state.modpackStates[modpackId] || createModpackState('installed')),
              status: 'installed'
            },
          },
        });
        return false;
      }

      // Check for download corruption errors
      if (errorMessage.includes('corrupted download') || errorMessage.includes('sha256 mismatch')) {
        setIntegrityErrorDialog({
          isOpen: true,
          modpackId,
          issues: [t('errors.reason.corruptDownload')]
        });

        dispatch({
          type: 'SET_MODPACK_STATE',
          payload: {
            id: modpackId,
            state: {
              ...(state.modpackStates[modpackId] || createModpackState('not_installed')),
              status: 'not_installed'
            },
          },
        });
        return false;
      }

      // Ordered from most specific to most general; every message is translated.
      // (The old chain matched any text containing "java" as "invalid Java" and
      // "no such file" as a ZIP extraction error.)
      const reasonKey =
        (errorMessage.includes('429') || errorMessage.includes('rate limit') || errorMessage.includes('too many requests')) ? 'rateLimit'
        : (errorMessage.includes('no space left') || errorMessage.includes('disk space') || errorMessage.includes('os error 112') || errorMessage.includes('os error 28')) ? 'diskSpace'
        : (errorMessage.includes('permission denied') || errorMessage.includes('access is denied') || errorMessage.includes('os error 5)')) ? 'permission'
        : (errorMessage.includes('authentication failed (401)') || errorMessage.includes('curseforge api authentication failed')) ? 'curseforgeAuth'
        : (errorMessage.includes('access forbidden (403)') || errorMessage.includes('curseforge api access forbidden')) ? 'curseforgeForbidden'
        : (errorMessage.includes('curseforge api') || errorMessage.includes('failed to retrieve any mod file information')) ? 'curseforgeApi'
        : (errorMessage.includes('invalid zip') || errorMessage.includes('could not find eocd') || errorMessage.includes('corrupted')) ? 'corruptFile'
        : (errorMessage.includes('install_in_progress')) ? 'installInProgress'
        : (errorMessage.includes('no_download_file')) ? 'noDownloadFile'
        : (errorMessage.includes('server_only')) ? 'serverOnly'
        : (errorMessage.includes('modpack_data_missing')) ? 'modpackDataMissing'
        : (errorMessage.includes('invalid_modpack')) ? 'invalidModpack'
        : (errorMessage.includes('failed to extract')) ? 'extractFailed'
        : (errorMessage.includes('could not copy')) ? 'copyFailed'
        : (errorMessage.includes('zip file not found')) ? 'zipNotFound'
        : (errorMessage.includes('java') && (errorMessage.includes('not found') || errorMessage.includes('no such file') || errorMessage.includes('exec format error') || errorMessage.includes('failed to start'))) ? 'java'
        : (errorMessage.includes('network') || errorMessage.includes('connection') || errorMessage.includes('error sending request') || errorMessage.includes('timed out')) ? 'network'
        : (errorMessage.includes('failed to download')) ? 'download'
        : null;

      const actionLabel = t(`errors.actionVerb.${action}`, { defaultValue: action });
      if (reasonKey) {
        userFriendlyError = t('errors.actionFailedWithReason', { action: actionLabel, reason: t(`errors.reason.${reasonKey}`) });
      } else {
        // Unknown error: keep the original text so support can see what happened
        const originalError = error instanceof Error ? error.message
          : typeof error === 'string' ? error
          : (error && typeof error === 'object' && 'message' in error) ? String((error as { message: unknown }).message)
          : String(error);
        userFriendlyError = t('errors.actionFailedWithReason', { action: actionLabel, reason: originalError });
      }

      // state.modpackStates still holds the status from before this action started
      const previousState = state.modpackStates[modpackId];
      const failedFirstInstall = action === 'install' &&
        (!previousState || previousState.status === 'not_installed' || previousState.failedFirstInstall === true);

      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id: modpackId,
          state: {
            ...(previousState || createModpackState('not_installed')),
            status: 'error',
            error: userFriendlyError,
            failedFirstInstall
          },
        },
      });

      // Check if this is a known error and show the helpful modal
      const knownError = matchKnownError(errorMessage);
      if (knownError) {
        setKnownErrorDialog({
          isOpen: true,
          modpackId,
          knownError,
          originalError: errorMessage
        });
      }

      throw error;
    }
  };

  const installModpack = (id: string) => performModpackAction('install', id);
  const updateModpack = (id: string) => performModpackAction('update', id);
  const launchModpack = (id: string) => performModpackAction('launch', id);
  const repairModpack = (id: string) => performModpackAction('repair', id);
  const reinstallModpack = (id: string) => performModpackAction('reinstall', id);

  const removeModpack = async (id: string) => {
    // Another action owns this card: neither its state nor its claim is ours to touch
    if (busyModpacksRef.current.has(id) || backgroundInstallsRef.current.has(id)) {
      toast.error(t('errors.removeBusy'));
      throw new Error('REMOVE_BUSY');
    }
    const previousState = state.modpackStates[id] || createModpackState('not_installed');
    // Seen by the auto-updater: it must not restart the launcher halfway through a delete
    busyModpacksRef.current.add(id);
    try {

      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id,
          state: {
            ...previousState,
            // Its own state: 'installing' showed a progress bar and a Cancel that did nothing
            status: 'removing'
          },
        },
      });

      await launcherService.removeModpack(id);

      // After successful removal, change state to not_installed
      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id,
          state: createModpackState('not_installed'),
        },
      });
    } catch (error) {
      console.error('❌ Error removing instance:', error);
      // Refused because the game or an install is using it: nothing was deleted
      if (String(error instanceof Error ? error.message : error).includes('REMOVE_BUSY')) {
        dispatch({ type: 'SET_MODPACK_STATE', payload: { id, state: previousState } });
        toast.error(t('errors.removeBusy'));
        throw error;
      }
      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id,
          state: {
            ...previousState,
            status: 'error',
            error: error instanceof Error ? error.message : 'Error al remover la instancia'
          },
        },
      });
      throw error;
    } finally {
      busyModpacksRef.current.delete(id);
    }
  };

  // Helper function to translate backend messages
  const translateBackendMessage = (message: string): string => {
    if (!message) return message;

    // Handle translation keys from backend
    if (message.startsWith('progress.')) {
      // Handle complex messages with parameters
      if (message.includes('|')) {
        const parts = message.split('|');
        const key = parts[0];

        if (key === 'progress.downloadingModpack') {
          // Format: "progress.downloadingModpack|current/total"
          const currentTotal = parts[1];
          return t('progress.downloadingModpack', {
            current: currentTotal.split('/')[0],
            total: currentTotal.split('/')[1]
          });
        }

        if (key === 'progress.downloadingMinecraft') {
          // Format: "progress.downloadingMinecraft|component|progress"
          const component = parts[1];
          const progressPart = parts[2];

          // Use component name to get specific translation
          const translationKey = component === 'Assets' ? 'progress.downloadingAssets' :
            component === 'Java' ? 'progress.downloadingJava' :
              component === 'Librerías' ? 'progress.downloadingLibraries' :
                component === 'Nativos' ? 'progress.downloadingNatives' :
                  'progress.downloadingMinecraftFiles';

          return `${t(translationKey)} (${progressPart})`;
        }

        if (key === 'progress.downloadingMinecraftFile') {
          // Format: "progress.downloadingMinecraftFile|fileName"
          const fileName = parts[1];
          return t('progress.downloadingMinecraftFile', {
            fileName
          });
        }

        if (key === 'progress.installingComponent') {
          // Format: "progress.installingComponent|component"
          const component = parts[1];
          return t('progress.installingComponent', {
            component
          });
        }

        if (key === 'progress.curseforgeApiError') {
          // Format: "progress.curseforgeApiError|error message"
          const error = parts[1];
          return t('progress.curseforgeApiError', {
            error
          });
        }
        if (key === 'progress.fetchingModInfoBatch') {
          // Format: "progress.fetchingModInfoBatch|current|total"
          const current = parts[1];
          const total = parts[2];
          return t('progress.fetchingModInfoBatch', {
            current,
            total
          });
        }
        if (key === 'progress.downloading') {
          // Format: "progress.downloading|Category|current/total"
          const category = parts[1];
          const currentTotal = parts[2] || '';
          const [current, total] = currentTotal.includes('/') ? currentTotal.split('/') : ['', ''];

          // Map category names to translation keys
          const categoryKey = category === 'Assets' ? 'progress.downloadingAssets' :
            category === 'Libraries' ? 'progress.downloadingLibraries' :
              category === 'Java Runtime' ? 'progress.downloadingJava' :
                category === 'Client' ? 'progress.downloadingMinecraft' :
                  'progress.downloadingFiles';

          if (current && total) {
            return `${t(categoryKey)} (${current}/${total})`;
          }
          return t(categoryKey);
        }
        if (key === 'progress.downloadingModsProgress') {
          // Format: "progress.downloadingModsProgress|current|total"
          const current = parts[1];
          const total = parts[2];
          return t('progress.downloadingModsProgress', {
            current,
            total
          });
        }
        if (key === 'progress.downloadingModrinthFiles') {
          // Format: "progress.downloadingModrinthFiles|total"
          const total = parts[1];
          return t('progress.downloadingModrinthFiles') + (total ? ` (${total})` : '');
        }
      }

      // Simple translation key
      return t(message);
    }

    return message;
  };

  // Check if there are any active operations
  const hasActiveOperations = Object.values(state.modpackStates).some(
    (modpackState: ModpackState) => ['installing', 'updating', 'repairing', 'launching', 'stopping', 'removing'].includes(modpackState.status)
  );

  const installModpackFromZip = async (filePath: string) => {
    let claimedImportId: string | null = null;
    try {
      // The backend reads only the manifest entry (the file itself can be hundreds of MB)
      const { manifest, isModrinth } = await readModpackManifest(filePath);

      // Same id as the service gives the backend install, so Cancel can find it
      const safeName = importedModpackId(manifest.name, filePath);
      // The same ZIP picked twice: the second import must not reset the first one's card
      if (busyModpacksRef.current.has(safeName) || backgroundInstallsRef.current.has(safeName)) {
        throw new Error('INSTALL_IN_PROGRESS: this modpack is already being imported');
      }
      busyModpacksRef.current.add(safeName);
      claimedImportId = safeName;
      const modpackName = importedModpackName(manifest.name, filePath);

      // Parse modloader info based on manifest type
      let modloaderInfo = { loader: 'forge', version: '' };
      let minecraftVersion = '';

      if (isModrinth) {
        // Modrinth stores modloader in dependencies map
        const deps = manifest.dependencies || {};
        minecraftVersion = deps['minecraft'] || '';

        if (deps['forge']) {
          modloaderInfo = { loader: 'forge', version: deps['forge'] };
        } else if (deps['neoforge']) {
          modloaderInfo = { loader: 'neoforge', version: deps['neoforge'] };
        } else if (deps['fabric-loader']) {
          modloaderInfo = { loader: 'fabric', version: deps['fabric-loader'] };
        } else if (deps['quilt-loader']) {
          modloaderInfo = { loader: 'quilt', version: deps['quilt-loader'] };
        }
      } else {
        // CurseForge format
        minecraftVersion = manifest.minecraft?.version || '';
        const modLoaderEntry = manifest.minecraft?.modLoaders?.[0]?.id || '';
        const parts = modLoaderEntry.split('-');
        modloaderInfo = { loader: parts[0] || 'forge', version: parts.slice(1).join('-') || '' };
      }

      // Save modpack data to localStorage for MyModpacksPage to use
      // This allows showing the real modpack name instead of "Importing modpack..."
      try {
        const modpackData = {
          id: safeName,
          name: modpackName,
          version: manifest.version || manifest.versionId || '',
          minecraftVersion,
          modloader: modloaderInfo.loader,
          modloaderVersion: modloaderInfo.version,
          category: 'community'
        };
        localStorage.setItem(`installing_modpack_${safeName}`, JSON.stringify(modpackData));
      } catch (e) {
        console.warn('Failed to save importing modpack data:', e);
      }

      // Set initial installing state
      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id: safeName,
          state: createModpackState('installing', {
            progress: {
              percentage: 0,
              currentFile: t('progress.preparing'),
              downloadSpeed: '',
              eta: '',
              step: 'initializing',
              generalMessage: t('myModpacks.importing.named', { name: modpackName }),
              detailMessage: ''
            }
          })
        }
      });

      // Create progress callback (at most one re-render every 250 ms)
      const progressThrottle = createProgressThrottle<ProgressInfo>((progress) => {
        dispatch({
          type: 'UPDATE_MODPACK_PROGRESS',
          payload: { id: safeName, progress },
        });
      });
      const onProgress = (progress: ProgressInfo) => {
        const generalMessage = translateBackendMessage(progress.generalMessage || '');

        progressThrottle.push({
          percentage: progress.percentage,
          currentFile: progress.currentFile,
          downloadSpeed: progress.downloadSpeed,
          eta: progress.eta,
          step: progress.step,
          generalMessage: generalMessage,
          detailMessage: progress.detailMessage
        });
      };

      // Install the modpack
      try {
        await launcherService.installModpackFromZip(filePath, onProgress);
      } catch (installError) {
        // Another install of this modpack is running: its card is not ours to reset
        if (String(installError instanceof Error ? installError.message : installError).includes('INSTALL_IN_PROGRESS')) {
          throw installError;
        }
        // Failed or cancelled: leave "installing", or the card stays stuck with a
        // Cancel button that has nothing left to stop
        try {
          localStorage.removeItem(`installing_modpack_${safeName}`);
        } catch (_e) {
          // Ignore cleanup errors
        }
        dispatch({
          type: 'SET_MODPACK_STATE',
          payload: { id: safeName, state: createModpackState('not_installed') },
        });
        busyModpacksRef.current.delete(safeName);
        claimedImportId = null;
        await loadModpackStates();
        throw installError;
      } finally {
        progressThrottle.cancel();
      }

      // Update state to installed
      dispatch({
        type: 'SET_MODPACK_STATE',
        payload: {
          id: safeName,
          state: createModpackState('installed')
        }
      });

      // Clean up localStorage used for import name display
      try {
        localStorage.removeItem(`installing_modpack_${safeName}`);
      } catch (_e) {
        // Ignore cleanup errors
      }

      // Reload instance states to reflect the new installation
      busyModpacksRef.current.delete(safeName);
      claimedImportId = null;
      await loadModpackStates();
    } catch (error) {
      // A cancel asked for by the player is not an error; the caller reports it
      if (!String(error instanceof Error ? error.message : error).includes('INSTALL_CANCELLED')) {
        console.error('Error installing modpack from ZIP:', error);
      }
      throw error;
    } finally {
      if (claimedImportId) busyModpacksRef.current.delete(claimedImportId);
    }
  };

  // The functions below close over `state`, so a fixed identity must still call the
  // closure of the latest render, as they did when they were recreated on every render
  const latestActions = useRef<LauncherActions>({
    updateUserSettings,
    refreshData,
    installModpack,
    installModpackFromZip,
    updateModpack,
    launchModpack,
    repairModpack,
    reinstallModpack,
    stopInstance: (id: string) => performModpackAction('stop', id),
    changeLanguage,
    removeModpack,
    installModpackVersion,
    refreshPermissions,
  });
  useLayoutEffect(() => {
    latestActions.current = {
      updateUserSettings,
      refreshData,
      installModpack,
      installModpackFromZip,
      updateModpack,
      launchModpack,
      repairModpack,
      reinstallModpack,
      stopInstance: (id: string) => performModpackAction('stop', id),
      changeLanguage,
      removeModpack,
      installModpackVersion,
      refreshPermissions,
    };
  });
  const actions = useMemo<LauncherActions>(() => ({
    updateUserSettings: (settings) => latestActions.current.updateUserSettings(settings),
    refreshData: () => latestActions.current.refreshData(),
    installModpack: (id) => latestActions.current.installModpack(id),
    installModpackFromZip: (filePath) => latestActions.current.installModpackFromZip(filePath),
    updateModpack: (id) => latestActions.current.updateModpack(id),
    launchModpack: (id) => latestActions.current.launchModpack(id),
    repairModpack: (id) => latestActions.current.repairModpack(id),
    reinstallModpack: (id) => latestActions.current.reinstallModpack(id),
    stopInstance: (id) => latestActions.current.stopInstance(id),
    changeLanguage: (language) => latestActions.current.changeLanguage(language),
    removeModpack: (id) => latestActions.current.removeModpack(id),
    installModpackVersion: (id, versionData) => latestActions.current.installModpackVersion(id, versionData),
    refreshPermissions: () => latestActions.current.refreshPermissions(),
  }), []);

  const contextValue: LauncherContextType = {
    modpacksData: state.modpacksData,
    modpackStates: state.modpackStates,
    userSettings: state.userSettings,
    currentLanguage: state.currentLanguage,
    isLoading: state.isLoading,
    bootReady: state.bootReady,
    error: state.error,
    isAuthenticating,
    hasActiveOperations,
    setIsAuthenticating,
    showUsernameDialog,
    setShowUsernameDialog,
    isOnline: state.isOnline,
    userPermissions: state.userPermissions,
    ...actions,
  };

  // Update ref with refreshData so the cache-clear listener can call it
  useEffect(() => {
    refreshDataRef.current = refreshData;
  }, [refreshData]);

  return (
    <LauncherContext.Provider value={contextValue}>
      <LauncherActionsContext.Provider value={actions}>
      {children}
      <FailedModsDialog
        isOpen={showFailedModsDialog}
        onClose={() => setShowFailedModsDialog(false)}
        failedMods={failedMods}
        modpackId={failedModsModpackId}
      />
      <RateLimitDialog
        isOpen={rateLimitDialog.isOpen}
        onClose={() => setRateLimitDialog(prev => ({ ...prev, isOpen: false }))}
        errorCode={rateLimitDialog.errorCode}
        limit={rateLimitDialog.limit}
        resetAt={rateLimitDialog.resetAt}
        onLogin={async () => {
          setRateLimitDialog(prev => ({ ...prev, isOpen: false }));
          setIsAuthenticating(true);
          try {
            await AuthService.getInstance().signInToLuminaKraftAccount();
          } catch (error) {
            console.error('Login failed:', error);
            setIsAuthenticating(false);
          }
        }}
        onJoinDiscord={async () => {
          setRateLimitDialog(prev => ({ ...prev, isOpen: false }));
          // Navigate to settings or trigger link
          // For now, just open settings page if possible, or trigger link
          // Actually, linking discord usually happens in settings.
          // We can emit an event or use a global navigation if available.
          // For now, let's just log.
        }}
      />
      <IntegrityErrorModal
        isOpen={integrityErrorDialog.isOpen}
        onClose={() => setIntegrityErrorDialog(prev => ({ ...prev, isOpen: false }))}
        onRepair={() => {
          if (integrityErrorDialog.modpackId) {
            const modpackId = integrityErrorDialog.modpackId;
            setIntegrityErrorDialog(prev => ({ ...prev, isOpen: false }));
            // Installation errors require full reinstall, not just Minecraft repair
            reinstallModpack(modpackId);
          }
        }}
        issues={integrityErrorDialog.issues || []}
        modpackName={integrityErrorDialog.modpackName}
        title={integrityErrorDialog.title}
      />
      <KnownErrorModal
        isOpen={knownErrorDialog.isOpen}
        onClose={() => setKnownErrorDialog(prev => ({ ...prev, isOpen: false }))}
        onRepair={() => {
          if (knownErrorDialog.modpackId) {
            const modpackId = knownErrorDialog.modpackId;
            setKnownErrorDialog(prev => ({ ...prev, isOpen: false }));
            // Installation errors require full reinstall, not just Minecraft repair
            reinstallModpack(modpackId);
          }
        }}
        knownError={knownErrorDialog.knownError!}
        modpackId={knownErrorDialog.modpackId}
        extraAction={knownErrorDialog.action === 'jvm_profile_off' && knownErrorDialog.modpackId
          ? {
            label: t('knownErrors.jvmProfileOff'),
            onClick: () => {
              turnOffInstanceJvmProfile(knownErrorDialog.modpackId)
                .then(() => toast.success(t('knownErrors.jvmProfileOffDone')))
                .catch(() => toast.error(t('knownErrors.jvmProfileOffFailed')));
            },
          }
          : undefined}
        originalError={knownErrorDialog.originalError}
      />
      </LauncherActionsContext.Provider>
    </LauncherContext.Provider>
  );
}

export function useLauncher() {
  const context = useContext(LauncherContext);
  if (context === undefined) {
    throw new Error('useLauncher must be used within a LauncherProvider');
  }
  return context;
}

/** Same functions as useLauncher(), without re-rendering on state changes. */
export function useLauncherActions() {
  const actions = useContext(LauncherActionsContext);
  if (actions === undefined) {
    throw new Error('useLauncherActions must be used within a LauncherProvider');
  }
  return actions;
}
