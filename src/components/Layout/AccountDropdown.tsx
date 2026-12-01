import React, { useState, useEffect } from 'react';
import { User as UserIcon, LogOut, LogIn, WifiOff, Gamepad2, Settings } from 'lucide-react';
import { useTranslation } from 'react-i18next';
import type { UserSettings } from '../../types/launcher';
import AuthService from '../../services/authService';
import toast from 'react-hot-toast';
import { supabase } from '../../services/supabaseClient';
import { ModpackManagementService } from '../../services/modpackManagementService';
import { Button } from '../Common/Button';
import { IconButton } from '../Common/IconButton';

interface MinecraftAccountDropdownProps {
  isOpen: boolean;
  onClose: () => void;
  anchorRef: React.RefObject<HTMLDivElement | null>;
  userSettings: UserSettings;
  onUpdateSettings: (_settings: UserSettings) => void;
  onNavigateToAccount?: () => void;
}

const MinecraftAccountDropdown: React.FC<MinecraftAccountDropdownProps> = ({
  isOpen,
  onClose,
  anchorRef,
  userSettings,
  onUpdateSettings,
  onNavigateToAccount,
}) => {
  const { t } = useTranslation();
  const [isAuthenticating, setIsAuthenticating] = useState(false);
  const [offlineUsername, setOfflineUsername] = useState(userSettings.username || 'Player');
  const [luminaKraftUser, setLuminaKraftUser] = useState<any>(null);

  useEffect(() => {
    const handleClickOutside = (event: MouseEvent) => {
      if (
        isOpen &&
        anchorRef.current &&
        !anchorRef.current.contains(event.target as Node) &&
        !(event.target as Element).closest('.minecraft-account-dropdown')
      ) {
        onClose();
      }
    };

    document.addEventListener('mousedown', handleClickOutside);
    return () => {
      document.removeEventListener('mousedown', handleClickOutside);
    };
  }, [isOpen, onClose, anchorRef]);

  // Listen for LuminaKraft profile updates
  useEffect(() => {
    const loadLuminaKraftUser = async () => {
      try {
        const { data: { user } } = await supabase.auth.getUser();
        setLuminaKraftUser(user);
      } catch (error) {
        console.error('Error loading LuminaKraft user:', error);
      }
    };

    // Load initial state
    loadLuminaKraftUser();

    // Listen for profile updates
    const handleProfileUpdate = () => {
      loadLuminaKraftUser();
    };

    window.addEventListener('luminakraft:profile-updated', handleProfileUpdate);

    return () => {
      window.removeEventListener('luminakraft:profile-updated', handleProfileUpdate);
    };
  }, []);

  // Initialize offline username from settings if not in Microsoft mode
  useEffect(() => {
    if (userSettings.authMethod !== 'microsoft') {
      setOfflineUsername(userSettings.username);
    }
  }, [userSettings]);

  if (!isOpen || !anchorRef.current) return null;

  const rect = anchorRef.current.getBoundingClientRect();
  // Position the dropdown ABOVE the player section if it's at the bottom of the sidebar
  // or adjust based on your layout. Assuming sidebar is full height and player is at top:
  // The Sidebar.tsx shows player section at the TOP. So dropdown should be BELOW.
  const style: React.CSSProperties = {
    position: 'absolute',
    top: rect.bottom + 8,
    left: rect.left,
  };

  const handleMicrosoftLogin = async () => {
    setIsAuthenticating(true);
    try {
      const authService = AuthService.getInstance();
      const account = await authService.authenticateWithMicrosoftModal();

      // Update ModpackManagementService with Microsoft account
      ModpackManagementService.getInstance().setMicrosoftAccount(account);

      const newSettings = {
        ...userSettings,
        authMethod: 'microsoft' as const,
        microsoftAccount: account,
        username: account.username
      };
      onUpdateSettings(newSettings);
      toast.success(t('toast.login'));
      onClose();
    } catch (error: any) {
      console.error('Microsoft login failed:', error);
      toast.error(t('errors.failedLogin'));
    } finally {
      setIsAuthenticating(false);
    }
  };

  const handleSwitchToOffline = () => {
    // Restore previous username or default
    const newSettings = {
      ...userSettings,
      authMethod: 'offline' as const,
      microsoftAccount: undefined,
      username: offlineUsername || 'Player'
    };
    onUpdateSettings(newSettings);
    toast.success(t('toast.offlineMode'));
  };

  const handleSaveOfflineUsername = () => {
    if (!offlineUsername.trim()) {
      toast.error(t('validation.usernameEmpty'));
      return;
    }

    const newSettings = {
      ...userSettings,
      username: offlineUsername.trim()
    };
    onUpdateSettings(newSettings);
    toast.success(t('toast.usernameUpdated'));
  };

  const isMicrosoft = userSettings.authMethod === 'microsoft' && userSettings.microsoftAccount;

  return (
    <div
      className="minecraft-account-dropdown z-dropdown w-72 bg-surface border border-line rounded-lg shadow-xl flex flex-col overflow-hidden animate-in fade-in zoom-in-95 duration-100"
      style={style}
    >
      <div className="p-4 border-b border-line bg-app/30">
        <h3 className="text-sm font-bold text-fg-secondary uppercase tracking-wider mb-1">{t('auth.microsoftAccount')}</h3>
        <p className="text-xs text-fg-muted">{t('auth.minecraftAccountDesc')}</p>
      </div>

      <div className="p-4 space-y-4">
        {/* Current Status */}
        <div className={`p-3 rounded-lg border ${isMicrosoft ? 'bg-success-solid/10 border-success-solid/30' : 'bg-surface-raised border-line'}`}>
          <div className="flex items-center space-x-3">
            <div className={`w-10 h-10 rounded flex items-center justify-center ${isMicrosoft ? 'bg-success-solid/20 text-success' : 'bg-surface-hover text-fg-secondary'}`}>
              {isMicrosoft ? <Gamepad2 className="w-6 h-6" aria-hidden="true" /> : <WifiOff className="w-6 h-6" aria-hidden="true" />}
            </div>
            <div>
              {isMicrosoft ? (
                <p className="text-fg font-medium">
                  {userSettings.microsoftAccount?.username}
                </p>
              ) : (
                <>
                  <p className="text-fg font-medium">{t('auth.offlineMode')}</p>
                  <p className="text-xs text-fg-secondary">{userSettings.username}</p>
                </>
              )}
            </div>
          </div>
        </div>

        {/* Actions */}
        {!isMicrosoft ? (
          <div className="space-y-3">
            {/* Offline Username Editor */}
            <div>
              <label htmlFor="account-dropdown-username" className="block text-xs text-fg-muted mb-1">{t('settings.username')}</label>
              <div className="flex space-x-2">
                <input
                  id="account-dropdown-username"
                  type="text"
                  value={offlineUsername}
                  onChange={(e) => setOfflineUsername(e.target.value)}
                  className="flex-1 min-w-0 bg-app border border-line-strong rounded px-2 py-1 text-sm text-fg placeholder-fg-muted"
                  placeholder={t('settings.usernamePlaceholder')}
                />
                <Button type="button" variant="secondary" size="sm" onClick={handleSaveOfflineUsername}>
                  {t('app.save')}
                </Button>
              </div>
            </div>

            <div className="relative">
              <div className="absolute inset-0 flex items-center">
                <div className="w-full border-t border-line"></div>
              </div>
              <div className="relative flex justify-center text-xs">
                <span className="px-2 bg-surface text-fg-muted">{t('common.or')}</span>
              </div>
            </div>

            <button
              type="button"
              onClick={handleMicrosoftLogin}
              disabled={isAuthenticating}
              aria-busy={isAuthenticating || undefined}
              className="w-full btn-primary flex items-center justify-center space-x-2 py-2"
            >
              {isAuthenticating ? (
                <span className="animate-pulse">{t('auth.signing')}</span>
              ) : (
                <>
                  <svg className="w-4 h-4" viewBox="0 0 21 21" fill="currentColor" aria-hidden="true">
                    <path d="M0 0h10v10H0V0zm11 0h10v10H11V0zM0 11h10v10H0V11zm11 0h10v10H11V11z" />
                  </svg>
                  <span>{t('auth.signInMicrosoft')}</span>
                </>
              )}
            </button>
            <p className="text-xs text-center text-fg-muted">
              {t('auth.microsoftDescription')}
            </p>
          </div>
        ) : (
          <div className="space-y-3">
            <Button type="button" variant="secondary" icon={LogOut} fullWidth onClick={handleSwitchToOffline}>
              {t('auth.offlineMode')}
            </Button>
            <p className="text-xs text-center text-fg-muted">
              {t('auth.offlineModeDescription')}
            </p>
          </div>
        )}

        {/* LuminaKraft Account Section */}
        <div className="pt-3 border-t border-line">
          <div className="flex items-center justify-between mb-2">
            <h4 className="text-xs font-bold text-fg-secondary uppercase tracking-wider">{t('settings.luminakraftAccount')}</h4>
          </div>
          {luminaKraftUser ? (
            <div className="flex items-center justify-between p-2 bg-lumina-500/10 border border-lumina-500/30 rounded">
              <div className="flex items-center space-x-2 min-w-0">
                <UserIcon className="w-4 h-4 text-accent shrink-0" aria-hidden="true" />
                <span className="text-sm text-fg truncate">{luminaKraftUser.user_metadata?.display_name || luminaKraftUser.email}</span>
              </div>
              <IconButton
                label={t('navigation.account')}
                icon={Settings}
                size="sm"
                onClick={() => {
                  onNavigateToAccount?.();
                  onClose();
                }}
              />
            </div>
          ) : (
            <Button
              type="button"
              variant="secondary"
              icon={LogIn}
              fullWidth
              onClick={() => {
                onNavigateToAccount?.();
                onClose();
              }}
            >
              {t('auth.signIn')}
            </Button>
          )}
        </div>
      </div>
    </div>
  );
};

export default MinecraftAccountDropdown;

