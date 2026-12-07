import { invoke } from '@tauri-apps/api/core';
import type { MicrosoftAccount, DiscordAccount } from '../types/launcher';
import { supabase, updateUser, type Tables } from './supabaseClient';
import { SESSION_STORAGE_KEY, closeSessionStorage, openSessionStorage } from './sessionGuard';
import { isUsableAccount } from '../utils/microsoftSession';
import { listen, type EventCallback, type UnlistenFn } from '@tauri-apps/api/event';

// Cache TTL constants for auth-related data
const AUTH_CACHE_TTL = {
  DISCORD_ACCOUNT: 5 * 60 * 1000, // 5 minutes - Discord profile rarely changes
  DISCORD_ROLES: 30 * 60 * 1000, // 30 minutes - roles change infrequently
} as const;

interface AuthCacheEntry<T> {
  data: T;
  timestamp: number;
  expiresAt: number;
}

type AuthFailure = { status?: number; code?: string; message?: string };

/** The server says this session or user is gone, as opposed to a passing failure */
function isGoneSession(error: AuthFailure): boolean {
  return ['user_not_found', 'session_not_found', 'session_expired', 'refresh_token_not_found',
    'refresh_token_already_used', 'user_banned'].includes(error.code ?? '')
    || /user .*does not exist/i.test(error.message ?? '');
}

/**
 * Starts the local callback server for one browser login and returns the `port` parameter to
 * give the website. It carries an unpredictable value the server demands back, as the query of
 * `http://localhost:<port>`. It travels inside `port` because the deployed website forwards
 * that parameter untouched and no other (temporary: SEC-05, to be a `state` of its own).
 */
async function startOAuthCallback(): Promise<string> {
  const state = Array.from(crypto.getRandomValues(new Uint8Array(32)), (byte) => byte.toString(16).padStart(2, '0')).join('');
  const port = await invoke<number>('start_oauth_server', { state });
  return `${port}?${state}`;
}

class AuthService {
  // In-memory cache for auth data
  private cache: Map<string, AuthCacheEntry<unknown>> = new Map();
  private static instance: AuthService;
  private oauthUnlisten: UnlistenFn | null = null;
  private oauthListenerTimer: ReturnType<typeof setTimeout> | null = null;

  /**
   * Like listen('oauth-callback'), but only one login waits for the browser at a time:
   * starting a new login (or 10 minutes passing) drops the previous listener, so
   * cancelled logins no longer pile up and fire together later.
   */
  private async listenOAuthCallback<T>(event: 'oauth-callback', handler: EventCallback<T>): Promise<UnlistenFn> {
    this.stopOAuthListener();
    const unlisten = await listen<T>(event, handler);
    this.oauthUnlisten = unlisten;
    this.oauthListenerTimer = setTimeout(() => this.stopOAuthListener(), 10 * 60 * 1000);
    return () => {
      if (this.oauthUnlisten === unlisten) {
        this.stopOAuthListener();
      } else {
        unlisten();
      }
    };
  }

  private stopOAuthListener(): void {
    if (this.oauthListenerTimer) clearTimeout(this.oauthListenerTimer);
    this.oauthListenerTimer = null;
    this.oauthUnlisten?.();
    this.oauthUnlisten = null;
  }

  /**
   * Store the session the website handed over. After 10 s the player is told it is slow, not
   * that it failed: the request cannot be withdrawn and may still succeed. Throws when it
   * failed, or when the player signed out or signed in again while it was running.
   */
  private async applyOAuthSession(access_token: string, refresh_token: string): Promise<void> {
    const attempt = ++this.signInAttempt;
    const epoch = this.sessionEpoch;
    const superseded = () => attempt !== this.signInAttempt || epoch !== this.sessionEpoch;
    const slow = setTimeout(() => {
      if (!superseded()) window.dispatchEvent(new CustomEvent('luminakraft:sign-in-pending'));
    }, 10000);
    openSessionStorage();
    try {
      const { error } = await supabase.auth.setSession({ access_token, refresh_token });
      if (error) throw error;
      if (superseded()) throw new Error('Sign-in superseded');
    } catch (error) {
      if (!superseded()) {
        window.dispatchEvent(new CustomEvent('luminakraft:sign-in-failed'));
        invoke('focus_window')?.catch(() => { /* the message is already shown */ });
      }
      throw error;
    } finally {
      clearTimeout(slow);
    }
  }
  private isSyncingDiscord: boolean = false; // Lock to prevent concurrent Discord data syncs
  private static readonly ROLE_FRESH_MS = 5 * 60 * 1000;
  private lastRoleSyncUserId: string | null = null; // Account the last sync was for
  private lastRoleSyncAt: number = 0; // Last successful role sync in this session (ms)
  private isSyncingRoles: boolean = false; // Lock to prevent concurrent Discord role syncs
  private signInAttempt = 0;
  private sessionEpoch = 0; // Grows each time a session is closed: older work is discarded
  private sessionRecovery: Promise<boolean> | null = null;

  private constructor() {
    // Globally listen to auth state changes to ensure caches don't persist across sessions
    supabase.auth.onAuthStateChange((event) => {
      if (event === 'SIGNED_OUT') {
        this.lastRoleSyncAt = 0;
        this.sessionEpoch++;
      }
      if (event === 'SIGNED_OUT' || event === 'SIGNED_IN' || event === 'USER_UPDATED') {
        this.clearPermissionCache();
      }
    });
  }

  public static getInstance(): AuthService {
    if (!AuthService.instance) {
      AuthService.instance = new AuthService();
    }
    return AuthService.instance;
  }

  // ============================================================================
  // CACHE METHODS
  // ============================================================================

  /**
   * Get cached data if valid (not expired)
   */
  private getCache<T>(key: string): T | null {
    const entry = this.cache.get(key) as AuthCacheEntry<T> | undefined;
    if (!entry) return null;

    // Check if expired
    if (entry.expiresAt < Date.now()) {
      this.cache.delete(key);
      return null;
    }

    return entry.data;
  }

  /**
   * Set cache entry with TTL
   */
  private setCache<T>(key: string, data: T, ttl: number): void {
    const now = Date.now();
    this.cache.set(key, {
      data,
      timestamp: now,
      expiresAt: now + ttl
    });
  }

  /**
   * Clear all auth-related caches (call after auth state changes)
   */
  public clearPermissionCache(): void {
    this.cache.clear();
  }

  /**
   * Check if user has an active Supabase session
   * Returns session info if exists
   */
  async checkSession(): Promise<boolean> {
    try {
      const { data: { session } } = await supabase.auth.getSession();

      if (session) {
        return true;
      }

      return false;
    } catch (error) {
      console.error('Error checking session:', error);
      return false;
    }
  }

  /**
   * Get the current Supabase session access token
   * Returns null if no session exists
   */
  async getSupabaseAccessToken(): Promise<string | null> {
    try {
      const { data: { session } } = await supabase.auth.getSession();
      return session?.access_token || null;
    } catch (error) {
      console.error('Error getting Supabase access token:', error);
      return null;
    }
  }

  /**
   * Sign out from LuminaKraft Account (Supabase session)
   * Note: This does NOT affect Microsoft Minecraft account (stored locally)
   */
  async signOutSupabase(): Promise<{ remote: boolean }> {
    this.sessionEpoch++;
    // Only this session: the player's other devices stay signed in. The local copy goes
    // even when the server cannot be told, and nothing still running may bring it back.
    closeSessionStorage();
    let failure: unknown;
    try {
      ({ error: failure } = (await supabase.auth.signOut({ scope: 'local' })) ?? {});
    } catch (error) {
      failure = error;
    }
    if (failure) {
      console.warn('Could not close the session on the server:', failure);
      // auth-js keeps the session when the server call fails; this removes it and notifies
      // the listeners. Not public API: covered by a test against the real library.
      await (supabase.auth as unknown as { _removeSession?: () => Promise<void> })._removeSession?.();
      localStorage.removeItem(SESSION_STORAGE_KEY);
    }

    // Clean up Discord provider tokens from localStorage
    localStorage.removeItem('discord_provider_refresh_token');

    // Clear cached permission data
    this.clearPermissionCache();

    return { remote: !failure };
  }

  /**
   * A request was rejected. Returns true when the session was renewed and it is worth asking
   * again. The session is closed only when the server says it no longer exists; temporary and
   * permission errors leave it alone. Simultaneous rejections share one renewal.
   */
  private recoverSession(error: AuthFailure): Promise<boolean> {
    const rejected = error.status === 401 || error.code === 'PGRST301' || error.code === 'bad_jwt'
      || /\bjwt\b/i.test(error.message ?? '');
    if (!rejected && !isGoneSession(error)) return Promise.resolve(false);
    this.sessionRecovery ??= (async () => {
      if (!isGoneSession(error)) {
        const { data, error: refreshError } = await supabase.auth.refreshSession();
        if (!refreshError && data.session) return true;
        if (!refreshError || !isGoneSession(refreshError)) return false;
      }
      console.warn('The LuminaKraft session no longer exists on the server, closing it');
      await this.signOutSupabase();
      return false;
    })()
      .catch(recoveryError => {
        console.warn('Could not renew the session:', recoveryError);
        return false;
      })
      .finally(() => { this.sessionRecovery = null; });
    return this.sessionRecovery;
  }

  private async getUserRecovering() {
    const result = await supabase.auth.getUser();
    if (result.error && await this.recoverSession(result.error)) return supabase.auth.getUser();
    return result;
  }

  /**
   * Creates a Microsoft authentication link
   */
  async createMicrosoftAuthLink(): Promise<string> {
    try {
      return await invoke<string>('create_microsoft_auth_link');
    } catch (error) {
      throw new Error(`Failed to create Microsoft auth link: ${error}`);
    }
  }

  /**
   * Authenticates with Microsoft using the authorization code
   */
  async authenticateMicrosoft(code: string): Promise<MicrosoftAccount> {
    try {
      const account = await invoke<MicrosoftAccount>('authenticate_microsoft', { code });
      if (!isUsableAccount(account)) throw new Error('MICROSOFT_AUTH_UNAVAILABLE: incomplete account');
      return account;
    } catch (error) {
      throw new Error(`Failed to authenticate with Microsoft: ${error}`);
    }
  }

  /**
   * Refreshes the Microsoft token
   */
  async refreshMicrosoftToken(refreshToken: string): Promise<MicrosoftAccount> {
    try {
      return await invoke<MicrosoftAccount>('refresh_microsoft_token', {
        refreshToken
      });
    } catch (error) {
      throw new Error(`Failed to refresh Microsoft token: ${error}`);
    }
  }

  /**
   * Validates if the Microsoft token is still valid
   */
  async validateMicrosoftToken(exp: number): Promise<boolean> {
    try {
      return await invoke<boolean>('validate_microsoft_token', { exp });
    } catch (error) {
      throw new Error(`Failed to validate Microsoft token: ${error}`);
    }
  }

  /**
   * Checks if the current Microsoft account needs token refresh
   */
  async checkAndRefreshToken(account: MicrosoftAccount): Promise<MicrosoftAccount | null> {
    try {
      const isValid = await this.validateMicrosoftToken(account.exp);

      if (!isValid) {
        return await this.refreshMicrosoftToken(account.refreshToken);
      }

      return account;
    } catch (error) {
      console.error('Failed to refresh Microsoft token:', error);
      return null;
    }
  }

  /**
   * Sign in to LuminaKraft Account using web-based OAuth flow
   * Opens browser to /auth/sign-in with HTTP server callback
   */
  async signInToLuminaKraftAccount(): Promise<boolean> {
    try {
      // 1. Start HTTP server and get port
      const port = await startOAuthCallback();

      // 2. Set up event listener for oauth callback
      const unlisten = await this.listenOAuthCallback<{
        access_token: string;
        refresh_token: string;
        provider_token?: string;
        provider_refresh_token?: string;
      }>(
        'oauth-callback',
        async (event) => {
          try {
            const { access_token, refresh_token, provider_token, provider_refresh_token } = event.payload;

            // Wait for the session before updating the UI

            await this.applyOAuthSession(access_token, refresh_token);

            // Focus the launcher window immediately
            try {
              await invoke('focus_window');
            } catch (focusError) {
              console.warn('Failed to focus window:', focusError);
            }

            // Wait a bit for session to be processed, then emit update event
            await new Promise(resolve => setTimeout(resolve, 500));

            // Emit profile update event (listeners will handle fetching user)
            this.emitProfileUpdate();

            // Run sync operations in background (don't block)
            setTimeout(async () => {
              try {
                const { data: { user } } = await supabase.auth.getUser();

                if (!user) {
                  return;
                }

                const identities = user.identities || [];
                const discordIdentity = identities.find((id: any) => id.provider === 'discord');
                const currentProvider = user.app_metadata.provider;

                if (currentProvider === 'discord' && provider_token) {
                  try {
                    await this.syncDiscordData(provider_token, provider_refresh_token);
                  } catch (err) {
                    console.error('SyncDiscordData failed:', err);
                  }
                } else if (discordIdentity) {
                  try {
                    await this.syncDiscordData();
                  } catch (err) {
                    console.error('Background SyncDiscordData failed:', err);
                  }
                }

                // Sync Microsoft data if available locally
                await this.syncMicrosoftData();
              } catch (err) {
                console.error('Background sync error:', err);
              }
            }, 1000);
          } catch (e) {
            console.error('Error in oauth-callback listener:', e);
          } finally {
            unlisten();
          }
        }
      );

      // 4. Open browser to sign in page
      const url = `https://luminakraft.com/auth/sign-in?launcher=true&port=${port}`;
      await invoke('open_url', { url });

      return true;
    } catch (error) {
      console.error('OAuth flow failed:', error);
      return false;
    }
  }

  /**
   * Sign up for LuminaKraft Account using web-based OAuth flow
   * Opens browser to /auth/sign-up with HTTP server callback
   */
  async signUpLuminaKraftAccount(): Promise<boolean> {
    try {

      // 1. Start HTTP server and get port
      const port = await startOAuthCallback();

      // 2. Set up event listener for oauth callback
      const unlisten = await this.listenOAuthCallback<{
        access_token: string;
        refresh_token: string;
        provider_token?: string;
        provider_refresh_token?: string;
      }>(
        'oauth-callback',
        async (event) => {
          try {
            const { access_token, refresh_token, provider_token, provider_refresh_token } = event.payload;

            // 3. Establish Supabase session with received tokens
            await this.applyOAuthSession(access_token, refresh_token);

            // Force refresh user
            const { data: { user } } = await supabase.auth.getUser();

            // NEW: Auto-detect and sync Discord data
            if (user) {
              const identities = user.identities || [];
              const discordIdentity = identities.find(id => id.provider === 'discord');
              const currentProvider = user.app_metadata.provider;

              if (currentProvider === 'discord' && provider_token) {
                try {
                  await this.syncDiscordData(provider_token, provider_refresh_token);
                } catch (err) {
                  console.error('SyncDiscordData failed:', err);
                }
              } else if (discordIdentity) {
                try {
                  await this.syncDiscordData();
                } catch (err) {
                  console.error('Background SyncDiscordData failed:', err);
                }
              }

              // Sync Microsoft data if available locally
              await this.syncMicrosoftData();
            }

            // Focus the launcher window
            try {
              await invoke('focus_window');
            } catch (focusError) {
              console.warn('Failed to focus window:', focusError);
            }
          } catch (e) {
            console.error('Error in oauth-callback listener:', e);
          } finally {
            unlisten();
          }
        }
      );

      // 4. Open browser to sign up page
      const url = `https://luminakraft.com/auth/sign-up?launcher=true&port=${port}`;
      await invoke('open_url', { url });

      return true;
    } catch (error) {
      console.error('OAuth flow failed:', error);
      return false;
    }
  }

  /**
   * Sync Microsoft/Minecraft data to LuminaKraft account if both are available
   * Called after successful login to either service.
   * 
   * IMPORTANT: This method strictly uses the LOCAL Minecraft authentication data (from localStorage)
   * to update the user's profile. It does NOT use the Supabase Auth provider data (Azure/Microsoft)
   * to fill these columns, as they represent distinct identities (Platform Login vs Game Profile).
   */
  async syncMicrosoftData(microsoftAccount?: MicrosoftAccount): Promise<void> {
    try {

      // 1. Get Microsoft Data (either passed or from local storage)
      let account = microsoftAccount;
      if (!account) {
        const saved = localStorage.getItem('LuminaKraftLauncher_settings');
        if (saved) {
          const settings = JSON.parse(saved);
          if (settings.authMethod === 'microsoft' && settings.microsoftAccount) {
            account = settings.microsoftAccount;
          }
        }
      }

      // Validate we have a valid Minecraft account structure (xuid is critical)
      // This ensures we are not using partial data or confusing it with Supabase provider data.
      if (!account || !account.xuid || !account.uuid) {
        return;
      }

      // 2. Get Supabase Session
      const { data: { session } } = await supabase.auth.getSession();
      if (!session) {
        return;
      }


      // 3. Update Database
      // We use the Minecraft Profile UUID for minecraft_uuid
      // We use the Xbox User ID (xuid) for microsoft_id (as it's the stable account ID)
      const { error } = await updateUser(session.user.id, {
        microsoft_id: account.xuid,
        minecraft_username: account.username,
        minecraft_uuid: account.uuid,
        is_minecraft_verified: true,
        microsoft_linked_at: new Date().toISOString()
      });

      if (error) {
        console.error('Failed to sync Microsoft data to DB:', error);
      } else {
        this.emitProfileUpdate();
      }

    } catch (error) {
      console.error('Error syncing Microsoft data:', error);
    }
  }

  /**
   * Authenticate Microsoft account for Minecraft premium only (local storage)
   * This does NOT create a LuminaKraft account - use signInToLuminaKraftAccount() for that
   */
  async authenticateMicrosoftMinecraft(): Promise<MicrosoftAccount> {
    const account = await this.authenticateWithMicrosoftModal();
    // Data is stored in UserSettings by the caller, not in Supabase
    return account;
  }

  /**
   * Opens Microsoft authentication in a modal window and completes the flow automatically
   */
  async authenticateWithMicrosoftModal(): Promise<MicrosoftAccount> {
    try {
      // Step 1: Open modal window and wait for auth code
      const authCode = await invoke<string>('open_microsoft_auth_modal');

      // Step 2: Complete authentication with the code
      const account = await this.authenticateMicrosoft(authCode);

      // Sync with LuminaKraft account if logged in
      await this.syncMicrosoftData(account);

      return account;
    } catch (error) {
      console.error('Error during Microsoft authentication:', error);
      throw new Error(`Authentication failed: ${error}`);
    }
  }

  // ============================================================================
  // DISCORD AUTHENTICATION METHODS
  // ============================================================================

  /**
   * Link Discord account using OAuth
   * Uses linkIdentity() if user is logged in, signInWithOAuth() otherwise
   * Opens Discord OAuth in external browser, redirects to luminakraft.com
   */
  async linkDiscordAccount(): Promise<boolean> {
    try {

      // Check if user is already logged in
      const { data: { session } } = await supabase.auth.getSession();

      // Allow both scenarios:
      // 1. No session → Sign up/Sign in with Discord (creates new account or logs in)
      // 2. Has session → Link Discord to existing account

      // 1. Start HTTP server and get port
      const port = await startOAuthCallback();

      // Construct redirect URL with port
      const redirectUrl = `https://luminakraft.com/auth-callback?launcher=true&port=${port}`;

      // 2. Set up event listener for oauth callback
      const unlisten = await this.listenOAuthCallback<{
        access_token: string;
        refresh_token: string;
        provider_token?: string;
        provider_refresh_token?: string;
      }>(
        'oauth-callback',
        async (event) => {
          try {
            const { access_token, refresh_token, provider_token, provider_refresh_token } = event.payload;

            // Wait for the session before updating the UI

            await this.applyOAuthSession(access_token, refresh_token);

            // Focus the launcher window immediately
            try {
              await invoke('focus_window');
            } catch (focusError) {
              console.warn('Failed to focus window:', focusError);
            }

            // Wait a bit for session to be processed
            await new Promise(resolve => setTimeout(resolve, 500));

            // Run Discord and Microsoft sync in background
            setTimeout(async () => {
              try {
                const { data: { user } } = await supabase.auth.getUser();
                if (user && provider_token) {
                  await this.syncDiscordData(provider_token, provider_refresh_token);
                }
                // Sync Microsoft data if available locally (for new accounts created via Discord)
                await this.syncMicrosoftData();

                // CRITICAL: Emit profile update AFTER sync is done so UI fetches fresh data
                this.emitProfileUpdate();
              } catch (err) {
                console.error('Background sync failed:', err);
              }
            }, 100); // Reduced delay since we want this to happen relatively fast
          } catch (e) {
            console.error('Error in oauth-callback listener (link):', e);
          } finally {
            unlisten();
          }
        }
      );

      let data, error;

      // 3. Initiate OAuth flow
      if (session) {
        // User logged in → Link identity
        const result = await supabase.auth.linkIdentity({
          provider: 'discord',
          options: {
            redirectTo: redirectUrl,
            scopes: 'identify guilds guilds.members.read',
            skipBrowserRedirect: true // This returns the URL instead of redirecting
          }
        });
        data = result.data;
        error = result.error;
      } else {
        // Fallback: No session → Sign in with OAuth
        const result = await supabase.auth.signInWithOAuth({
          provider: 'discord',
          options: {
            redirectTo: redirectUrl,
            scopes: 'identify guilds guilds.members.read',
            skipBrowserRedirect: true
          }
        });
        data = result.data;
        error = result.error;
      }

      if (error || !data?.url) {
        console.error('Discord OAuth error:', error);
        return false;
      }

      // 4. Open OAuth URL in external browser
      await invoke('open_url', { url: data.url });

      return true;
    } catch (error) {
      console.error('Error linking Discord account:', error);
      return false;
    }
  }

  /**
   * Sync Discord data from Supabase session to database
   * Call this after user returns from OAuth authorization
   * @param providerToken Optional Discord OAuth access token for role sync
   * @param providerRefreshToken Optional Discord OAuth refresh token for future syncs
   */
  async syncDiscordData(providerToken?: string, providerRefreshToken?: string): Promise<boolean> {
    // Prevent concurrent syncs (race condition protection)
    if (this.isSyncingDiscord) {
      return false;
    }

    this.isSyncingDiscord = true;
    const epoch = this.sessionEpoch;

    try {
      // Get the fresh user data after setting session
      const { data: { user }, error: userError } = await this.getUserRecovering();

      if (userError || !user) {
        console.error('Failed to get user after setting session:', userError);
        return false;
      }


      // Fetch Discord user data from API using provider_token
      let discordUser: any = null;

      if (providerToken) {
        try {
          const response = await fetch('https://discord.com/api/users/@me', {
            headers: {
              'Authorization': `Bearer ${providerToken}`
            }
          });

          if (!response.ok) {
            console.error('Failed to fetch Discord user data:', response.status);
          } else {
            discordUser = await response.json();
          }
        } catch (error) {
          console.error('Error fetching Discord user data:', error);
        }
      }

      // Fallback to user metadata if API fetch failed
      if (!discordUser) {
        // CRITICAL: Only use metadata if the current provider IS Discord.
        // Otherwise we risk using Microsoft metadata for Discord fields if logged in via Microsoft.
        if (user.app_metadata.provider === 'discord') {
          discordUser = {
            id: user.user_metadata?.provider_id,
            username: user.user_metadata?.username || user.user_metadata?.custom_claims?.username,
            global_name: user.user_metadata?.global_name || user.user_metadata?.custom_claims?.global_name,
            avatar_url: user.user_metadata?.avatar_url,
            avatar: user.user_metadata?.avatar
          };
        }
      }

      if (discordUser?.id) {

        // Update users table with Discord data
        // Note: username is the actual Discord username, global_name is the display name
        // Discord eliminated discriminators, so we don't save it anymore

        // Extract avatar hash
        // If from API: avatar is just the hash
        // If from metadata: avatar_url might be full URL
        let avatarHash = discordUser.avatar || null;
        if (discordUser.avatar_url && !avatarHash) {
          // URL format: https://cdn.discordapp.com/avatars/USER_ID/HASH.png
          const avatarMatch = discordUser.avatar_url.match(/avatars\/\d+\/([^.?]+)/);
          avatarHash = avatarMatch ? avatarMatch[1] : null;
        }

        // Build full CDN URL from hash (a_ prefix = animated GIF)
        const discordAvatarUrl = avatarHash
          ? `https://cdn.discordapp.com/avatars/${discordUser.id}/${avatarHash}.${avatarHash.startsWith('a_') ? 'gif' : 'png'}`
          : null;

        // Clean username - remove discriminator if present (legacy format username#0000)
        let cleanUsername = discordUser.username || '';
        if (cleanUsername.includes('#')) {
          cleanUsername = cleanUsername.split('#')[0];
        }

        // Fetch current user data to calculate display_name with priority
        const { data: currentUser } = await supabase
          .from('users')
          .select('minecraft_username, email, display_name')
          .eq('id', user.id)
          .single<{
            minecraft_username: string | null;
            email: string | null;
            display_name: string | null;
          }>();

        // Calculate display_name with priority: DB display_name > Discord global_name > Discord username > Minecraft username > Email > User
        const currentDisplayName = currentUser?.display_name;
        // Only overwrite if current display_name is missing, empty, or "User"
        // If user has set a custom display_name via ProfileEditor, KEEP IT.
        const shouldOverwrite = !currentDisplayName || currentDisplayName === 'User' || currentDisplayName === '';

        const calculated_display_name = shouldOverwrite
          ? (discordUser.global_name ||
            cleanUsername ||
            currentUser?.minecraft_username ||
            currentUser?.email?.split('@')[0] ||
            'User')
          : currentDisplayName;

        const updateData = {
          discord_id: discordUser.id,
          discord_username: cleanUsername,
          discord_global_name: discordUser.global_name,
          discord_avatar: avatarHash,
          avatar_url: discordAvatarUrl,
          discord_linked_at: new Date().toISOString(), // Track when Discord was linked
          email: discordUser.email || currentUser?.email, // Use Discord email if available
          display_name: calculated_display_name
        };

        const { error: updateError } = await updateUser(user.id, updateData);

        if (updateError) {
          console.error('Failed to update user with Discord data:', updateError);
          return false;
        }

      }

      // Capture anonymous username from localStorage if applicable
      // This should happen ONLY if:
      // 1. User does NOT have Microsoft linked (microsoft_id is null)
      // 2. minecraft_username is currently null (no username set yet)
      const { data: currentUserData } = await supabase
        .from('users')
        .select('microsoft_id, minecraft_username')
        .eq('id', user.id)
        .single<{
          microsoft_id: string | null;
          minecraft_username: string | null;
        }>();

      const hasMicrosoft = !!currentUserData?.microsoft_id;
      const hasMinecraftUsername = !!currentUserData?.minecraft_username;

      if (!hasMicrosoft && !hasMinecraftUsername) {
        // User is Discord-only with no username → Try to capture from localStorage
        const savedUsername = this.getAnonymousUsernameFromLocalStorage();

        if (savedUsername && savedUsername !== 'Player') {

          const now = new Date().toISOString();
          const captureData = {
            minecraft_username: savedUsername,
            minecraft_username_history: [{
              username: savedUsername,
              from: now,
              to: null
            }]
          };

          const { error: captureError } = await updateUser(user.id, captureData);

          if (captureError) {
            console.error('Failed to capture anonymous username:', captureError);
          }
        }
      }

      // Save provider refresh token in localStorage for future syncs
      if (providerRefreshToken && epoch === this.sessionEpoch) {
        localStorage.setItem('discord_provider_refresh_token', providerRefreshToken);
      }


      // Trigger role sync with provider token if available
      const rolesSuccess = await this.syncDiscordRoles(providerToken, providerRefreshToken);

      if (rolesSuccess) {
        // Note: syncDiscordRoles() already emits profile-updated event after successful sync
      } else {
        console.warn('Discord data synced but role sync failed');
      }

      return true;
    } catch (error) {
      console.error('Error syncing Discord data:', error);
      return false;
    } finally {
      // Always release the lock
      this.isSyncingDiscord = false;
    }
  }

  /**
   * Sync Discord roles from server
   * Calls sync-discord-roles Edge Function
   * @param providerToken Optional Discord OAuth access token
   * @param providerRefreshToken Optional Discord OAuth refresh token
   */
  async syncDiscordRoles(providerToken?: string, providerRefreshToken?: string): Promise<boolean> {
    // Prevent concurrent role syncs (race condition protection)
    if (this.isSyncingRoles) {
      return false;
    }

    this.isSyncingRoles = true;
    const epoch = this.sessionEpoch;

    try {

      const { data: { session } } = await supabase.auth.getSession();

      if (!session) {
        console.error('No session, cannot sync roles');
        return false;
      }

      // Get Discord access token from:
      // 1. Parameter (from initial login)
      // 2. Session provider_token (if available)
      let discordAccessToken = providerToken || session.provider_token;

      // Get refresh token from parameter or localStorage
      const refreshToken = providerRefreshToken || localStorage.getItem('discord_provider_refresh_token');


      // If we don't have access token but have refresh token, Edge Function will handle it
      if (!discordAccessToken && !refreshToken) {
        console.error('No Discord access token or refresh token available');
        return false;
      }


      // Call Edge Function with access token OR refresh token
      const { data, error } = await supabase.functions.invoke('sync-discord-roles', {
        body: {
          userId: session.user.id,
          discordAccessToken: discordAccessToken || undefined,
          discordRefreshToken: refreshToken || undefined
        }
      });

      if (error) {
        console.error('Failed to sync Discord roles:', error);
        console.error('Error details:', JSON.stringify(error, null, 2));
        return false;
      }


      // Signed out or changed account while the server was answering: all of it is stale
      const { data: { session: latest } } = await supabase.auth.getSession();
      if (epoch !== this.sessionEpoch || latest?.user.id !== session.user.id) return false;

      // Update refresh token if a new one was returned (token rotation)
      if (data.newRefreshToken) {
        localStorage.setItem('discord_provider_refresh_token', data.newRefreshToken);
      }

      // invoke() resolves once the edge function has finished writing, so there is
      // nothing to wait for before components refresh their data
      if (data.success) {
        this.lastRoleSyncAt = Date.now();
        this.lastRoleSyncUserId = session.user.id;
        // The listeners read the account again: they must not get the copy from before the sync
        this.clearPermissionCache();
        this.emitProfileUpdate();
      }

      return data.success;
    } catch (error) {
      console.error('Error syncing Discord roles:', error);
      return false;
    } finally {
      // Always release the lock
      this.isSyncingRoles = false;
    }
  }

  /**
   * Refresh roles before a publish/edit action, but not again if they were
   * refreshed a moment ago: every edit used to pay a network round trip (plus a
   * fixed wait) for roles that had not changed. The server still enforces
   * permissions through RLS.
   */
  async ensureRolesFresh(maxAgeMs: number = AuthService.ROLE_FRESH_MS): Promise<void> {
    if (Date.now() - this.lastRoleSyncAt < maxAgeMs) {
      // getSession reads the stored session: no network. A different account re-syncs.
      const { data: { session } } = await supabase.auth.getSession();
      if (session?.user.id === this.lastRoleSyncUserId) return;
    }
    await this.syncDiscordRoles();
  }

  /**
   * Check if Discord roles need refresh
   * Returns true if last sync was more than 6 hours ago
   */
  async shouldSyncDiscordRoles(): Promise<boolean> {
    try {
      const { data: { user } } = await this.getUserRecovering();

      if (!user) return false;

      const readProfile = () => supabase
          .from('users')
          .select('last_discord_sync, discord_linked_at')
          .eq('id', user.id)
          .single<Pick<Tables<'users'>, 'last_discord_sync' | 'discord_linked_at'>>();
      let { data: profile, error: profileError } = await readProfile();
      if (profileError && await this.recoverSession(profileError)) {
        ({ data: profile, error: profileError } = await readProfile());
      }
      if (profileError) console.warn('Could not read the user profile:', profileError.message);

      if (!profile || !profile.discord_linked_at) {
        return false; // No Discord linked (discord_linked_at is NULL)
      }

      if (!profile.last_discord_sync) {
        return true; // Never synced
      }

      const lastSync = new Date(profile.last_discord_sync);
      const sixHoursAgo = new Date(Date.now() - 6 * 60 * 60 * 1000);

      return lastSync < sixHoursAgo;
    } catch (error) {
      console.error('Error checking sync status:', error);
      return false;
    }
  }

  /**
   * Get Discord account info from database
   * Cached for 5 minutes to reduce redundant network calls during navigation
   */
  async getDiscordAccount(): Promise<DiscordAccount | null> {
    const cacheKey = 'discord_account';

    // Check cache first
    const cached = this.getCache<DiscordAccount | null>(cacheKey);
    if (cached !== null) {
      return cached;
    }

    try {
      const { data: { user } } = await this.getUserRecovering();

      if (!user) return null;

      const readProfile = () => supabase
          .from('users')
          .select('discord_id, discord_username, discord_global_name, discord_avatar, discord_linked_at, is_discord_member, has_partner_role, partner_id, discord_roles, last_discord_sync')
          .eq('id', user.id)
          .single<Pick<Tables<'users'>, 'discord_id' | 'discord_username' | 'discord_global_name' | 'discord_avatar' | 'discord_linked_at' | 'is_discord_member' | 'has_partner_role' | 'partner_id' | 'discord_roles' | 'last_discord_sync'>>();
      let { data: profile, error: profileError } = await readProfile();
      if (profileError && await this.recoverSession(profileError)) {
        ({ data: profile, error: profileError } = await readProfile());
      }
      if (profileError) console.warn('Could not read the user profile:', profileError.message);

      // Discord is linked only if discord_linked_at is NOT NULL
      if (!profile || !profile.discord_id || !profile.discord_linked_at) {
        // Cache null result too to avoid repeated checks
        this.setCache(cacheKey, null, AUTH_CACHE_TTL.DISCORD_ACCOUNT);
        return null;
      }

      const result: DiscordAccount = {
        id: profile.discord_id,
        username: profile.discord_username || '',
        globalName: profile.discord_global_name,
        discriminator: undefined, // Discord eliminated discriminators
        avatar: profile.discord_avatar || undefined,
        isMember: profile.is_discord_member || false,
        hasPartnerRole: profile.has_partner_role || false,
        partnerId: profile.partner_id,
        roles: Array.isArray(profile.discord_roles) ? profile.discord_roles as string[] : [],
        lastSync: profile.last_discord_sync
      };

      // Cache the result
      this.setCache(cacheKey, result, AUTH_CACHE_TTL.DISCORD_ACCOUNT);
      return result;
    } catch (error) {
      console.error('Error getting Discord account:', error);
      return null;
    }
  }

  /**
   * Unlink Discord account
   */
  async unlinkDiscordAccount(): Promise<boolean> {
    try {
      const { data: { user } } = await supabase.auth.getUser();

      if (!user) return false;


      // Remove refresh token from localStorage
      localStorage.removeItem('discord_provider_refresh_token');

      // Unlink Discord identity from Supabase Auth
      // Note: This may fail if manual linking is disabled in Supabase project settings
      // but we continue anyway to clean up the database
      try {
        const { data: identities } = await supabase.auth.getUserIdentities();

        const discordIdentity = identities?.identities?.find(
          (identity) => identity.provider === 'discord'
        );

        if (discordIdentity) {
          const { error: unlinkError } = await supabase.auth.unlinkIdentity(discordIdentity);

          if (unlinkError) {
            // Manual linking may be disabled in Supabase - this is not critical
            // The Discord data will still be cleaned from the database
            console.warn('Could not unlink Discord OAuth identity (manual linking may be disabled):', unlinkError.message);
          }
        }
      } catch (identityError) {
        console.warn('Error unlinking Discord identity (continuing with database cleanup):', identityError);
      }

      // Fetch current user data to recalculate display_name
      const { data: currentUser } = await supabase
        .from('users')
        .select('minecraft_username, email')
        .eq('id', user.id)
        .single<{
          minecraft_username: string | null;
          email: string | null;
        }>();

      // Recalculate display_name without Discord (priority: Minecraft > Email > User)
      const calculated_display_name =
        currentUser?.minecraft_username ||
        currentUser?.email?.split('@')[0] ||
        'User';

      // Clear ALL Discord data in database (including roles and partner status)
      const unlinkData: any = {
        discord_id: null,
        discord_username: null,
        discord_global_name: null,
        discord_avatar: null,
        discord_linked_at: null,
        is_discord_member: false,
        has_partner_role: false,
        partner_id: null,
        discord_roles: null,
        last_discord_sync: null,
        display_name: calculated_display_name
      };

      const { error } = await updateUser(user.id, unlinkData);

      if (error) {
        console.error('Failed to update user in database:', error);
        return false;
      }

      this.clearPermissionCache();
      this.emitProfileUpdate();
      return true;
    } catch (error) {
      console.error('Error unlinking Discord account:', error);
      return false;
    }
  }

  /**
   * Link any OAuth provider (GitHub, Google, Azure, etc.)
   */
  async linkProvider(provider: 'github' | 'google' | 'azure'): Promise<boolean> {
    try {

      // Check if user is already logged in
      const { data: { session } } = await supabase.auth.getSession();

      if (!session) {
        console.error('No active session. User must sign in first.');
        return false;
      }

      // 1. Start HTTP server and get port
      const port = await startOAuthCallback();

      // Construct redirect URL with port
      const redirectUrl = `https://luminakraft.com/auth-callback?launcher=true&port=${port}`;

      // 2. Set up event listener for oauth callback
      const unlisten = await this.listenOAuthCallback<{
        access_token: string;
        refresh_token: string;
        provider_token?: string;
        provider_refresh_token?: string;
      }>(
        'oauth-callback',
        async (event) => {
          try {
            const { access_token, refresh_token } = event.payload;

            // Wait for the session before updating the UI

            await this.applyOAuthSession(access_token, refresh_token);

            // Focus the launcher window immediately
            try {
              await invoke('focus_window');
            } catch (focusError) {
              console.warn('Failed to focus window:', focusError);
            }

            // Wait a bit for session to be processed, then emit update event
            await new Promise(resolve => setTimeout(resolve, 500));

            // Emit profile update event (listeners will handle fetching user)
            this.emitProfileUpdate();
          } catch (e) {
            console.error(`Error in oauth-callback listener (${provider} link):`, e);
          } finally {
            unlisten();
          }
        }
      );

      // 3. Link identity
      const { data, error } = await supabase.auth.linkIdentity({
        provider: provider,
        options: {
          redirectTo: redirectUrl,
          skipBrowserRedirect: true
        }
      });

      if (error || !data?.url) {
        console.error(`${provider} OAuth error:`, error);
        return false;
      }

      // 4. Open OAuth URL in external browser
      await invoke('open_url', { url: data.url });

      return true;
    } catch (error) {
      console.error(`Error linking ${provider} account:`, error);
      return false;
    }
  }

  /**
   * Unlink any OAuth provider (GitHub, Google, Azure, etc.)
   */
  async unlinkProvider(provider: 'github' | 'google' | 'azure' | 'discord'): Promise<boolean> {
    try {
      // Discord requires special handling to clean up database
      if (provider === 'discord') {
        return await this.unlinkDiscordAccount();
      }

      const { data: { user } } = await supabase.auth.getUser();

      if (!user) return false;


      // Get user identities
      const { data: identities } = await supabase.auth.getUserIdentities();

      const identity = identities?.identities?.find(
        (id) => id.provider === provider
      );

      if (!identity) {
        return false;
      }

      const { error: unlinkError } = await supabase.auth.unlinkIdentity(identity);

      if (unlinkError) {
        console.error(`Failed to unlink ${provider}:`, unlinkError);
        return false;
      }

      return true;
    } catch (error) {
      console.error(`Error unlinking ${provider} account:`, error);
      return false;
    }
  }

  /**
   * Get all linked providers for the current user
   */
  async getLinkedProviders(): Promise<{ provider: string; email?: string; id: string }[]> {
    try {
      const { data: identities } = await supabase.auth.getUserIdentities();

      if (!identities?.identities) {
        return [];
      }

      return identities.identities.map(identity => ({
        provider: identity.provider,
        email: identity.identity_data?.email,
        id: identity.id
      }));
    } catch (error) {
      console.error('Error getting linked providers:', error);
      return [];
    }
  }

  /**
   * Delete the user's account
   * Calls the delete-account Edge Function to remove data from auth and public tables
   */
  async deleteAccount(): Promise<boolean> {
    try {
      const { data: { session } } = await supabase.auth.getSession();

      if (!session) {
        console.error('No session, cannot delete account');
        return false;
      }

      const { error } = await supabase.functions.invoke('delete-account', {
        body: { userId: session.user.id }
      });

      if (error) {
        console.error('Failed to delete account:', error);
        throw error;
      }

      // Sign out after successful deletion
      await this.signOutSupabase();
      return true;
    } catch (error) {
      console.error('Error deleting account:', error);
      return false;
    }
  }

  // ============================================================================
  // MINECRAFT USERNAME MANAGEMENT
  // ============================================================================

  /**
   * Update Minecraft username in database
   * Only works for authenticated users (Microsoft/Discord)
   * Maintains history of username changes with timestamps
   */
  async updateMinecraftUsername(newUsername: string): Promise<boolean> {
    try {
      const { data: { session } } = await supabase.auth.getSession();

      if (!session) {
        console.error('No session, cannot update username');
        return false;
      }

      if (session.user.is_anonymous) {
        return false;
      }

      // Get current user data
      const { data: currentUser } = await supabase
        .from('users')
        .select('minecraft_username, minecraft_username_history, microsoft_id')
        .eq('id', session.user.id)
        .single<{
          minecraft_username: string | null;
          minecraft_username_history: any;
          microsoft_id: string | null;
        }>();

      // PROTECTION: Don't allow username changes if user has Microsoft linked
      if (currentUser?.microsoft_id) {
        console.error('Cannot change username: Microsoft account is linked (username comes from Microsoft)');
        return false;
      }

      // If username hasn't changed, skip update
      if (currentUser?.minecraft_username === newUsername) {
        return true;
      }

      const now = new Date().toISOString();
      const history = Array.isArray(currentUser?.minecraft_username_history)
        ? currentUser.minecraft_username_history as Array<{ username: string; from: string; to: string | null }>
        : [];

      // Close previous entry if exists
      if (currentUser?.minecraft_username) {
        const updatedHistory = history.map((entry) =>
          entry.to === null
            ? { ...entry, to: now }
            : entry
        );

        // Add new entry
        updatedHistory.push({
          username: newUsername,
          from: now,
          to: null
        });

        const updateData = {
          minecraft_username: newUsername,
          minecraft_username_history: updatedHistory,
          updated_at: now
        };
        const { error } = await updateUser(session.user.id, updateData);

        if (error) {
          console.error('Failed to update username with history:', error);
          return false;
        }
      } else {
        // First username for authenticated user
        const firstUpdateData = {
          minecraft_username: newUsername,
          minecraft_username_history: [{
            username: newUsername,
            from: now,
            to: null
          }],
          updated_at: now
        };
        const { error } = await updateUser(session.user.id, firstUpdateData);

        if (error) {
          console.error('Failed to set initial username:', error);
          return false;
        }
      }

      return true;
    } catch (error) {
      console.error('Error updating Minecraft username:', error);
      return false;
    }
  }

  // ============================================================================
  // HELPER METHODS
  // ============================================================================

  /**
   * Get anonymous username from localStorage
   * Used when linking Discord to preserve user's chosen username
   */
  private getAnonymousUsernameFromLocalStorage(): string | null {
    try {
      const saved = localStorage.getItem('LuminaKraftLauncher_settings');
      if (saved) {
        const settings = JSON.parse(saved);
        return settings.username || null;
      }
    } catch (error) {
      console.error('Error reading username from localStorage:', error);
    }
    return null;
  }

  private emitProfileUpdate() {
    if (typeof window !== 'undefined') {
      window.dispatchEvent(new CustomEvent('luminakraft:profile-updated'));
    }
  }
}

export default AuthService; 