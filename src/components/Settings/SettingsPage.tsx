import React, { useState, useEffect } from 'react';
import { useTranslation } from 'react-i18next';
import { invoke } from '@tauri-apps/api/core';
import { User, HardDrive, Save, Wifi, WifiOff, RefreshCw, Trash2, Server, Languages, XCircle, Zap, Shield, FileText, FolderOpen } from 'lucide-react';
import { useLauncher } from '../../contexts/LauncherContext';
import LauncherService from '../../services/launcherService';
import MetaStorageSettings from './MetaStorageSettings';
import DataLocationSettings from './DataLocationSettings';
import toast from 'react-hot-toast';
import { JVM_PROFILES } from '../../utils/jvmProfile';
import JavaRuntimeSettings from './JavaRuntimeSettings';
import SupportLogs from './SupportLogs';

interface SettingsPageProps {
  onNavigationBlocked?: () => void;
}

const SettingsPage: React.FC<SettingsPageProps> = ({ onNavigationBlocked }) => {
  const { t } = useTranslation();
  const { userSettings, updateUserSettings, currentLanguage, changeLanguage, hasActiveOperations } = useLauncher();

  const [formData, setFormData] = useState(userSettings);
  const [hasChanges, setHasChanges] = useState(false);
  const [usernameError, setUsernameError] = useState<string | null>(null);
  const [shakeAttempts, setShakeAttempts] = useState(0);
  const [isShaking, setIsShaking] = useState(false);
  const [apiStatus, setApiStatus] = useState<'checking' | 'online' | 'offline'>(() => {
    const saved = typeof window !== 'undefined' ? localStorage.getItem('LK_lastApiStatus') : null;
    return saved === 'online' || saved === 'offline' ? saved : 'offline';
  });
  const [lastCheckedAt, setLastCheckedAt] = useState<number | null>(() => {
    const saved = typeof window !== 'undefined' ? localStorage.getItem('LK_lastApiCheckAt') : null;
    return saved ? Number(saved) : null;
  });
  const [isTestingConnection, setIsTestingConnection] = useState(false);
  const [systemRam, setSystemRam] = useState<number>(65536); // Default to 64GB in MB, will be updated
  // Java runtime handled internally by Lyceris; no user-facing settings.

  useEffect(() => {
    setFormData(userSettings);
  }, [userSettings]);

  useEffect(() => {
    const isDifferent = JSON.stringify(formData) !== JSON.stringify(userSettings);
    setHasChanges(isDifferent);
  }, [formData, userSettings]);

  // Fetch system RAM on mount (in MB)
  useEffect(() => {
    const fetchSystemRam = async () => {
      try {
        const totalBytes = await invoke<number>('get_system_memory');
        // Convert to MB for RAM settings
        const totalMB = Math.floor(totalBytes / 1024 / 1024);
        setSystemRam(totalMB);
      } catch (error) {
        console.error('Failed to get system RAM:', error);
        // Keep default of 65536 MB (64GB) if fetch fails
      }
    };
    fetchSystemRam();
  }, []);

  const checkAPIStatus = async () => {
    setApiStatus('checking');
    try {
      const isHealthy = await LauncherService.getInstance().checkAPIHealth();
      const status: 'online' | 'offline' = isHealthy ? 'online' : 'offline';
      setApiStatus(status);
      const now = Date.now();
      setLastCheckedAt(now);
      if (typeof window !== 'undefined') {
        localStorage.setItem('LK_lastApiStatus', status);
        localStorage.setItem('LK_lastApiCheckAt', String(now));
      }
    } catch (_error) {
      const status: 'online' | 'offline' = 'offline';
      setApiStatus(status);
      const now = Date.now();
      setLastCheckedAt(now);
      if (typeof window !== 'undefined') {
        localStorage.setItem('LK_lastApiStatus', status);
        localStorage.setItem('LK_lastApiCheckAt', String(now));
      }
    }
  };

  const handleInputChange = (field: string, value: any) => {
    setFormData(prev => ({
      ...prev,
      [field]: value
    }));
    if (field === 'username') {
      const trimmed = value.trim();
      if (trimmed === '') {
        setUsernameError(t('settings.usernameRequired'));
      } else if (trimmed.length > 16) {
        setUsernameError(t('settings.usernameTooLong'));
      } else {
        setUsernameError(null);
      }
    }
  };

  const handleLanguageChange = async (language: string) => {
    try {
      await changeLanguage(language);
      toast.success(t('settings.saved'));
    } catch (_error) {
      console.error('Error changing language:', _error);
    }
  };

  const handleSave = () => {
    if (usernameError) {
      toast.error(t('settings.usernameInvalidToast'));
      return;
    }
    updateUserSettings(formData);
    setHasChanges(false);
    toast.success(t('settings.saved'));
  };

  const handleDiscard = () => {
    setFormData(userSettings);
    setHasChanges(false);
    toast(t('settings.changesDiscarded'));
  };

  const handleTestConnection = async () => {
    setIsTestingConnection(true);
    await checkAPIStatus();
    setIsTestingConnection(false);
  };

  const handleClearCache = () => {
    LauncherService.getInstance().clearCache();
    toast.success(t('settings.saved'));
  };

  const triggerShake = () => {
    if (isShaking) return; // Prevent multiple simultaneous shakes

    setShakeAttempts(prev => prev + 1);
    setIsShaking(true);

    // Reset shake after animation completes
    setTimeout(() => {
      setIsShaking(false);
    }, 600); // Animation duration

    // Reset attempts after 3 seconds of no attempts
    setTimeout(() => {
      setShakeAttempts(0);
    }, 3000);
  };

  // Expose the navigation blocking function
  React.useEffect(() => {
    if (hasChanges && onNavigationBlocked) {
      (window as any).blockNavigation = () => {
        triggerShake();
        return false; // Block navigation
      };
    } else {
      (window as any).blockNavigation = null;
    }

    return () => {
      (window as any).blockNavigation = null;
    };
  }, [hasChanges, onNavigationBlocked]);

  const MIN_RAM = 512; // 512 MB minimum
  const MAX_RAM = systemRam; // Use system RAM as maximum (in MB)
  const RAM_STEP = 64; // 64 MB steps
  const SNAP_RANGE = 256; // Snap to common values if within this range

  // Generate snap points (powers of 2 starting from 1024: 1GB, 2GB, 4GB, 8GB, 16GB, 32GB...)
  const snapPoints = React.useMemo(() => {
    const points: number[] = [];
    let memory = 1024; // Start at 1 GB
    while (memory <= MAX_RAM) {
      points.push(memory);
      memory *= 2;
    }
    return points;
  }, [MAX_RAM]);

  // Find if value is close to a snap point
  const snapToNearestPoint = (value: number): number => {
    for (const point of snapPoints) {
      if (Math.abs(value - point) <= SNAP_RANGE) {
        return point;
      }
    }
    return value;
  };

  const handleRamSliderChange = (value: number) => {
    // Round to nearest step
    const stepped = Math.round(value / RAM_STEP) * RAM_STEP;
    // Snap to common values if close
    const snapped = snapToNearestPoint(stepped);
    const clampedValue = Math.max(MIN_RAM, Math.min(MAX_RAM, snapped));
    handleInputChange('allocatedRam', clampedValue);
  };

  const handleRamTextChange = (value: string) => {
    // Allow empty string for better UX while typing
    if (value === '') {
      return;
    }

    const numValue = parseInt(value, 10);
    if (!isNaN(numValue)) {
      // Round to nearest step and clamp (no snap for manual input)
      const stepped = Math.round(numValue / RAM_STEP) * RAM_STEP;
      const clampedValue = Math.max(MIN_RAM, Math.min(MAX_RAM, stepped));
      handleInputChange('allocatedRam', clampedValue);
    }
  };

  const handleRamTextBlur = (value: string) => {
    // On blur, ensure we have a valid value
    const numValue = parseInt(value, 10);
    if (isNaN(numValue) || value === '') {
      // Reset to current value if invalid
      const input = document.querySelector('input[type="number"]') as HTMLInputElement;
      if (input) {
        input.value = formData.allocatedRam.toString();
      }
    }
  };

  const languageOptions = [
    { value: 'es', label: 'Español', name: 'Español' },
    { value: 'en', label: 'English', name: 'English' }
  ];

  const getStatusIcon = () => {
    switch (apiStatus) {
      case 'checking':
        return <RefreshCw className="w-5 h-5 text-warning animate-spin" />;
      case 'online':
        return <Wifi className="w-5 h-5 text-success" />;
      case 'offline':
        return <WifiOff className="w-5 h-5 text-danger" />;
    }
  };

  const getStatusText = () => {
    let base = '';
    switch (apiStatus) {
      case 'checking':
        base = t('settings.checking');
        break;
      case 'online':
        base = t('settings.connected');
        break;
      case 'offline':
        base = t('settings.disconnected');
        break;
    }
    if (apiStatus !== 'checking' && lastCheckedAt) {
      const time = new Date(lastCheckedAt).toLocaleString();
      return `${base} (${time})`;
    }
    return base;
  };

  const getStatusColor = () => {
    switch (apiStatus) {
      case 'checking':
        return 'text-warning';
      case 'online':
        return 'text-success';
      case 'offline':
        return 'text-danger';
    }
  };

  // Java runtime handled internally by Lyceris; no user-facing settings.

  const isSaveDisabled = !!usernameError;

  const getShakeClass = () => {
    if (!isShaking) return '';
    if (shakeAttempts === 1) return 'shake-light';
    if (shakeAttempts === 2) return 'shake-medium';
    if (shakeAttempts === 3) return 'shake-heavy';
    return 'shake-extreme';
  };

  return (
    <div className={`h-full overflow-auto ${getShakeClass()}`}>
      <div className="page">
        {/* Header */}
        <div>
          <h1 className="page-title mb-2">{t('settings.title')}</h1>
          <p className="page-subtitle">
            {t('settings.settingsDescription')}
          </p>
        </div>

        <div className="space-y-8">
          {/* Language Settings */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <Languages className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.language')}</h2>
            </div>

            <div className="space-y-4">
              <div>
                <label className="block text-fg-secondary text-sm font-medium mb-2">
                  {t('settings.selectLanguage')}
                </label>
                <div className="relative">
                  <select
                    value={currentLanguage}
                    onChange={(e) => handleLanguageChange(e.target.value)}
                    disabled={hasActiveOperations}
                    className={`input-field w-full appearance-none pr-10 ${hasActiveOperations
                      ? 'cursor-not-allowed opacity-50'
                      : 'cursor-pointer'
                      }`}
                  >
                    {languageOptions.map(option => (
                      <option key={option.value} value={option.value} className="bg-surface text-fg">
                        {option.label}
                      </option>
                    ))}
                  </select>
                  <div className="absolute inset-y-0 right-0 flex items-center pr-3 pointer-events-none">
                    <Languages className={`w-5 h-5 ${hasActiveOperations ? 'text-fg-secondary' : 'text-fg-secondary'}`} />
                  </div>
                </div>
                {hasActiveOperations && (
                  <div className="mt-2 p-3 bg-orange-600/20 border border-orange-600/30 rounded-lg">
                    <p className="text-orange-400 text-sm">
                      {t('settings.languageDisabledDuringOperations')}
                    </p>
                  </div>
                )}
              </div>
            </div>
          </div>

          {/* API Status */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <Server className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.api')}</h2>
            </div>

            <div className="space-y-4">
              <div className="flex items-center justify-between p-4 bg-surface-raised rounded-lg">
                <div className="flex items-center space-x-3">
                  {getStatusIcon()}
                  <div>
                    <p className={`font-medium ${getStatusColor()}`}>
                      {getStatusText()}
                    </p>
                    <p className="text-fg-secondary text-sm">
                      Servicios de LuminaKraft
                    </p>
                  </div>
                </div>
                <button
                  onClick={handleTestConnection}
                  disabled={isTestingConnection}
                  className="btn-secondary inline-flex items-center space-x-2"
                >
                  <RefreshCw className={`w-4 h-4 mr-2 ${isTestingConnection ? 'animate-spin' : ''}`} />
                  {t('settings.testConnection')}
                </button>
              </div>

              {/* Description & separate version box removed per design update */}

              <div className="flex items-center space-x-4">
                <button
                  onClick={handleClearCache}
                  className="btn-secondary inline-flex items-center space-x-2"
                >
                  <Trash2 className="w-4 h-4" />
                  <span>{t('settings.clearCache')}</span>
                </button>
              </div>
            </div>
          </div>

          {/* User Settings */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <User className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.general')}</h2>
            </div>

            <div className="space-y-4">
              <div>
                <label className="block text-fg-secondary text-sm font-medium mb-2">
                  {t('settings.username')}
                </label>
                <input
                  type="text"
                  value={formData.username}
                  onChange={(e) => handleInputChange('username', e.target.value)}
                  placeholder={t('settings.usernamePlaceholder')}
                  className="input-field w-full"
                  disabled={formData.authMethod === 'microsoft'}
                  maxLength={16}
                />
                <p className="text-fg-secondary text-xs mt-1">
                  {formData.authMethod === 'microsoft'
                    ? t('auth.usernameFromMicrosoft')
                    : t('settings.usernameDescription')
                  }
                </p>
                {usernameError && (
                  <p className="text-danger text-xs mt-1 flex items-center"><XCircle className="w-4 h-4 mr-1" /> {usernameError}</p>
                )}
              </div>

              <div className="flex items-center justify-between">
                <div className="flex-1">
                  <label className="block text-fg-secondary text-sm font-medium mb-1">
                    {t('settings.tray.hideOnLaunch')}
                  </label>
                  <p className="text-fg-secondary text-xs">
                    {t('settings.tray.hideOnLaunchDesc')}
                  </p>
                </div>
                <div className="flex items-center">
                  <label className="relative inline-flex items-center cursor-pointer">
                    <input
                      type="checkbox"
                      checked={formData.hideToTrayOnLaunch === true}
                      onChange={(e) => handleInputChange('hideToTrayOnLaunch', e.target.checked)}
                      className="sr-only peer"
                    />
                    <div className="w-11 h-6 bg-surface-hover peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-lumina-300/20 rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-lumina-600"></div>
                  </label>
                </div>
              </div>

              <div className="flex items-center justify-between">
                <div className="flex-1">
                  <label className="block text-fg-secondary text-sm font-medium mb-1">
                    {t('settings.discordPresence.title')}
                  </label>
                  <p className="text-fg-secondary text-xs">
                    {t('settings.discordPresence.desc')}
                  </p>
                </div>
                <div className="flex items-center">
                  <label className="relative inline-flex items-center cursor-pointer">
                    <input
                      type="checkbox"
                      checked={formData.discordRichPresence !== false}
                      onChange={(e) => handleInputChange('discordRichPresence', e.target.checked)}
                      className="sr-only peer"
                    />
                    <div className="w-11 h-6 bg-surface-hover peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-lumina-300/20 rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-lumina-600"></div>
                  </label>
                </div>
              </div>

              <div className="flex items-center justify-between">
                <div className="flex-1">
                  <label className="block text-fg-secondary text-sm font-medium mb-1">
                    {t('settings.worldBackups.title')}
                  </label>
                  <p className="text-fg-secondary text-xs">
                    {t('settings.worldBackups.desc')}
                  </p>
                </div>
                <div className="flex items-center">
                  <label className="relative inline-flex items-center cursor-pointer">
                    <input
                      type="checkbox"
                      aria-label={t('settings.worldBackups.title')}
                      checked={formData.backupWorldsBeforeUpdate !== false}
                      onChange={(e) => handleInputChange('backupWorldsBeforeUpdate', e.target.checked)}
                      className="sr-only peer"
                    />
                    <div className="w-11 h-6 bg-surface-hover peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-lumina-300/20 rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-lumina-600"></div>
                  </label>
                </div>
              </div>
            </div>
          </div>

          {/* Performance Settings */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <HardDrive className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.performance')}</h2>
            </div>

            <div className="space-y-6">
              <div>
                <label className="block text-fg-secondary text-sm font-medium mb-2">
                  {t('settings.ramAllocationLabel')}
                </label>

                {/* RAM allocation display with inline editing */}
                <div className="flex items-center justify-between mb-4">
                  <div className="flex items-center space-x-3">
                    <input
                      type="number"
                      min={MIN_RAM}
                      max={MAX_RAM}
                      step={RAM_STEP}
                      value={formData.allocatedRam}
                      onChange={(e) => handleRamTextChange(e.target.value)}
                      onBlur={(e) => handleRamTextBlur(e.target.value)}
                      className="bg-transparent border-0 text-fg text-lg font-medium w-20 text-center focus:outline-none focus:bg-surface-raised rounded px-1"
                    />
                    <span className="text-fg text-lg font-medium">MB</span>
                  </div>
                  <div className="text-fg-secondary text-sm">
                    <p>{t('settings.ramRecommended')}</p>
                  </div>
                </div>

                {/* Slider with snap point markers */}
                <div className="mb-4">
                  {/* Snap point markers */}
                  <div className="relative h-3 mb-1">
                    <div className="absolute inset-0" style={{ marginLeft: '6px', marginRight: '6px' }}>
                      {snapPoints.map((point) => (
                        <div
                          key={point}
                          className={`absolute w-1 h-3 rounded-sm transition-colors ${point <= formData.allocatedRam ? 'bg-blue-500' : 'bg-dark-500'
                            }`}
                          style={{
                            left: `${((point - MIN_RAM) / (MAX_RAM - MIN_RAM)) * 100}%`,
                            transform: 'translateX(-50%)'
                          }}
                          title={`${point} MB (${(point / 1024).toFixed(0)} GB)`}
                        />
                      ))}
                    </div>
                  </div>
                  <input
                    type="range"
                    min={MIN_RAM}
                    max={MAX_RAM}
                    step={RAM_STEP}
                    value={formData.allocatedRam}
                    onChange={(e) => handleRamSliderChange(parseInt(e.target.value, 10))}
                    className="w-full h-2 bg-surface-hover rounded-lg appearance-none cursor-pointer slider"
                    style={{
                      background: `linear-gradient(to right, #3b82f6 0%, #3b82f6 ${((formData.allocatedRam - MIN_RAM) / (MAX_RAM - MIN_RAM)) * 100}%, #374151 ${((formData.allocatedRam - MIN_RAM) / (MAX_RAM - MIN_RAM)) * 100}%, #374151 100%)`
                    }}
                  />
                  <div className="flex justify-between text-xs text-fg-secondary mt-1">
                    <span>{MIN_RAM} MB</span>
                    <span>{MAX_RAM} MB</span>
                  </div>
                </div>
              </div>

              {/* Java performance profile (extra JVM arguments); "off" launches as before */}
              <div>
                <label htmlFor="jvm-profile-global" className="block text-fg-secondary text-sm font-medium mb-1">
                  {t('settings.jvmProfile.title')}
                </label>
                <p className="text-fg-secondary text-xs mb-2">{t('settings.jvmProfile.desc')}</p>
                <select
                  id="jvm-profile-global"
                  value={formData.jvmProfile ?? 'off'}
                  onChange={(e) => handleInputChange('jvmProfile', e.target.value)}
                  className="input-field w-full cursor-pointer"
                >
                  {JVM_PROFILES.map((profile) => (
                    <option key={profile} value={profile} className="bg-surface text-fg">
                      {t(`settings.jvmProfile.${profile}`)}
                    </option>
                  ))}
                </select>
              </div>

              {/* Java distribution: optional Eclipse Temurin */}
              <div>
                <h3 className="text-fg text-sm font-semibold mb-2">{t('settings.java')}</h3>
                <JavaRuntimeSettings
                  enabled={formData.javaDistribution === 'temurin'}
                  onEnabledChange={(on) => handleInputChange('javaDistribution', on ? 'temurin' : 'mojang')}
                />
              </div>
            </div>
          </div>

          {/* Resource Management */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <Zap className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.resourceManagement')}</h2>
            </div>

            <div className="space-y-8">
              {/* Concurrent Downloads */}
              <div>
                <div className="flex justify-between items-start mb-2">
                  <div className="flex-1 pr-4">
                    <label className="block text-fg-secondary text-sm font-medium">
                      {t('settings.maxConcurrentDownloads')}
                    </label>
                    <p className="text-fg-secondary text-xs mt-1">
                      {t('settings.maxConcurrentDownloadsDesc')}
                    </p>
                  </div>
                  <div className="bg-surface-raised px-3 py-1 rounded text-fg font-mono text-sm min-w-[3rem] text-center">
                    {formData.maxConcurrentDownloads || 10}
                  </div>
                </div>
                <input
                  type="range"
                  min="1"
                  max="10"
                  step="1"
                  value={formData.maxConcurrentDownloads || 10}
                  onChange={(e) => handleInputChange('maxConcurrentDownloads', parseInt(e.target.value, 10))}
                  className="w-full h-2 bg-surface-hover rounded-lg appearance-none cursor-pointer slider"
                  style={{
                    background: `linear-gradient(to right, #3b82f6 0%, #3b82f6 ${(((formData.maxConcurrentDownloads || 10) - 1) / 9) * 100}%, #374151 ${(((formData.maxConcurrentDownloads || 10) - 1) / 9) * 100}%, #374151 100%)`
                  }}
                />
                <div className="flex justify-between text-xs text-fg-secondary mt-1">
                  <span>1</span>
                  <span>10</span>
                </div>
              </div>

              {/* Concurrent Writes */}
              <div>
                <div className="flex justify-between items-start mb-2">
                  <div className="flex-1 pr-4">
                    <label className="block text-fg-secondary text-sm font-medium">
                      {t('settings.maxConcurrentWrites')}
                    </label>
                    <p className="text-fg-secondary text-xs mt-1">
                      {t('settings.maxConcurrentWritesDesc')}
                    </p>
                  </div>
                  <div className="bg-surface-raised px-3 py-1 rounded text-fg font-mono text-sm min-w-[3rem] text-center">
                    {formData.maxConcurrentWrites || 10}
                  </div>
                </div>
                <input
                  type="range"
                  min="1"
                  max="50"
                  step="1"
                  value={formData.maxConcurrentWrites || 10}
                  onChange={(e) => handleInputChange('maxConcurrentWrites', parseInt(e.target.value, 10))}
                  className="w-full h-2 bg-surface-hover rounded-lg appearance-none cursor-pointer slider"
                  style={{
                    background: `linear-gradient(to right, #3b82f6 0%, #3b82f6 ${(((formData.maxConcurrentWrites || 10) - 1) / 49) * 100}%, #374151 ${(((formData.maxConcurrentWrites || 10) - 1) / 49) * 100}%, #374151 100%)`
                  }}
                />
                <div className="flex justify-between text-xs text-fg-secondary mt-1">
                  <span>1</span>
                  <span>50</span>
                </div>
              </div>
            </div>
          </div>

          {/* Animation Settings */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <Zap className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.animations')}</h2>
            </div>

            <div className="space-y-4">
              <div className="flex items-center justify-between">
                <div className="flex-1">
                  <label className="block text-fg-secondary text-sm font-medium mb-1">
                    {t('settings.enableAnimations')}
                  </label>
                  <p className="text-fg-secondary text-xs">
                    {t('settings.enableAnimationsDesc')}
                  </p>
                </div>
                <div className="flex items-center">
                  <label className="relative inline-flex items-center cursor-pointer">
                    <input
                      type="checkbox"
                      checked={formData.enableAnimations !== false}
                      onChange={(e) => handleInputChange('enableAnimations', e.target.checked)}
                      className="sr-only peer"
                    />
                    <div className="w-11 h-6 bg-surface-hover peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-lumina-300/20 rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-lumina-600"></div>
                  </label>
                </div>
              </div>

              <div className="flex items-center justify-between">
                <div className="flex-1">
                  <label className="block text-fg-secondary text-sm font-medium mb-1">
                    {t('settings.lowPowerMode')}
                  </label>
                  <p className="text-fg-secondary text-xs">
                    {t('settings.lowPowerModeDesc')}
                  </p>
                </div>
                <div className="flex items-center">
                  <label className="relative inline-flex items-center cursor-pointer">
                    <input
                      type="checkbox"
                      checked={formData.lowPowerMode === true}
                      onChange={(e) => handleInputChange('lowPowerMode', e.target.checked)}
                      className="sr-only peer"
                    />
                    <div className="w-11 h-6 bg-surface-hover peer-focus:outline-none peer-focus:ring-4 peer-focus:ring-lumina-300/20 rounded-full peer peer-checked:after:translate-x-full peer-checked:after:border-white after:content-[''] after:absolute after:top-[2px] after:left-[2px] after:bg-white after:rounded-full after:h-5 after:w-5 after:transition-all peer-checked:bg-lumina-600"></div>
                  </label>
                </div>
              </div>
            </div>
          </div>

          {/* Meta Storage Settings */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <HardDrive className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('metaStorage.title')}</h2>
            </div>

            <MetaStorageSettings />
          </div>

          {/* Data folder location */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-4">
              <FolderOpen className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.dataLocation.title')}</h2>
            </div>
            <DataLocationSettings />
          </div>

          {/* Support: launcher logs */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-4">
              <FileText className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.supportLogs.title')}</h2>
            </div>
            <p className="text-fg-secondary text-sm mb-4">{t('settings.supportLogs.descriptionShare')}</p>
            <SupportLogs />
            <button
              onClick={() => invoke('open_logs_folder').catch(() => toast.error(t('settings.supportLogs.openFailed')))}
              className="btn-secondary flex items-center space-x-2 mt-4"
            >
              <FolderOpen className="w-4 h-4" />
              <span>{t('settings.supportLogs.openFolder')}</span>
            </button>
          </div>

          {/* Prereleases Settings */}
          <div className="card">
            <div className="flex items-center space-x-3 mb-6">
              <Shield className="w-6 h-6 text-accent" />
              <h2 className="text-fg text-xl font-semibold">{t('settings.prereleases')}</h2>
            </div>

            <div className="space-y-4">
              <label className="flex items-center space-x-3 p-3 rounded-lg border border-line-strong hover:border-line-strong transition-colors cursor-pointer">
                <input
                  type="checkbox"
                  checked={formData.autoUpdate !== false}
                  onChange={(e) => setFormData(prev => ({ ...prev, autoUpdate: e.target.checked }))}
                  className="w-5 h-5 text-lumina-600 bg-surface-raised border-line-strong rounded focus:ring-lumina-500 focus:ring-2"
                />
                <div className="flex-1">
                  <div className="text-fg font-medium">{t('settings.autoUpdate')}</div>
                  <div className="text-fg-secondary text-sm">{t('settings.autoUpdateDesc')}</div>
                </div>
              </label>

              <label className="flex items-center space-x-3 p-3 rounded-lg border border-line-strong hover:border-line-strong transition-colors cursor-pointer">
                <input
                  type="checkbox"
                  checked={formData.enablePrereleases || false}
                  onChange={(e) => setFormData(prev => ({ ...prev, enablePrereleases: e.target.checked }))}
                  className="w-5 h-5 text-lumina-600 bg-surface-raised border-line-strong rounded focus:ring-lumina-500 focus:ring-2"
                />
                <div className="flex-1">
                  <div className="text-fg font-medium">{t('settings.enablePrereleases')}</div>
                  <div className="text-fg-secondary text-sm">{t('settings.enablePrereleasesDesc')}</div>
                </div>
              </label>
            </div>
          </div>

          {/* Save Button */}
          {hasChanges && (
            <div className={`sticky bottom-0 bg-app border-t border-line p-4 -mx-6 ${isShaking ? 'unsaved-changes-pulse' : ''}`}>
              <div className="flex justify-between items-center">
                <p className="text-fg-secondary text-sm">
                  {t('settings.unsavedChanges')}
                </p>
                <div className="flex space-x-2">
                  <button
                    onClick={handleDiscard}
                    className="btn-secondary inline-flex items-center space-x-2"
                  >
                    {t('settings.discardChanges')}
                  </button>
                  <button
                    onClick={handleSave}
                    className={`btn-primary inline-flex items-center space-x-2 ${isSaveDisabled ? 'opacity-50 cursor-not-allowed' : ''}`}
                    disabled={isSaveDisabled}
                  >
                    <Save className="w-4 h-4" />
                    <span>{t('settings.saveChanges')}</span>
                  </button>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};

export default SettingsPage;
