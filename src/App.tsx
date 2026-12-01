import { useState, useEffect, lazy, Suspense } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { relaunch, exit } from '@tauri-apps/plugin-process';
import { LauncherProvider, useLauncher } from './contexts/LauncherContext';
import { AnimationProvider, useAnimation } from './contexts/AnimationContext';
import Sidebar from './components/Layout/Sidebar';
import HomePage from './components/Home/HomePage';
import ModpacksPage from './components/Modpacks/ModpacksPage';
// Lazy-loaded routes (non-home, less frequently visited)
const MyModpacksPage = lazy(() => import('./components/Modpacks/MyModpacksPage'));
const PublishModpackForm = lazy(() => import('./components/Modpacks/PublishModpackForm'));
const EditModpackForm = lazy(() => import('./components/Modpacks/EditModpackForm'));
const PublishedModpacksPage = lazy(() => import('./components/Modpacks/PublishedModpacksPage'));
const SettingsPage = lazy(() => import('./components/Settings/SettingsPage'));
const AboutPage = lazy(() => import('./components/About/AboutPage'));
const AccountPage = lazy(() => import('./components/Account/AccountPage'));
import UpdateDialog from './components/UpdateDialog';
import { AlertTriangle, RefreshCw } from 'lucide-react';
import LauncherService from './services/launcherService';
import { updateService, UpdateInfo } from './services/updateService';
import { isSupabaseConfigured } from './services/supabaseClient';
import './App.css';
import { Toaster } from 'react-hot-toast';
import { useTranslation, Trans } from 'react-i18next';
import { UsernameRequiredDialog } from './components/UsernameRequiredDialog';
import { LoadingModal } from './components/Common/LoadingModal';
import { SetupWizard } from './components/Onboarding/SetupWizard';
import { OfflineBanner } from './components/Common/OfflineBanner';

// Design tokens as CSS variables (defined in App.css) for libraries that need color strings.
const tokens = {
  surface: 'var(--lk-surface)',
  success: 'var(--lk-success)',
  danger: 'var(--lk-danger)',
};

function AppContent() {
  const [activeSection, setActiveSection] = useState('home');
  const [selectedModpackId, setSelectedModpackId] = useState<string | null>(null);
  const [lastSelectedModpackId, setLastSelectedModpackId] = useState<string | null>(null);
  const [lastPublishedSection, setLastPublishedSection] = useState<string>('published-modpacks');
  const [isTransitioning, setIsTransitioning] = useState(false);
  const [updateInfo, setUpdateInfo] = useState<UpdateInfo | null>(null);
  const [showUpdateDialog, setShowUpdateDialog] = useState(false);
  const [isInstallingUpdate, setIsInstallingUpdate] = useState(false);
  const [updateProgress, setUpdateProgress] = useState<{ current: number; total: number }>({ current: 0, total: 0 });
  const [modpacksPageKey, setModpacksPageKey] = useState(0); // Key to force re-render of ModpacksPage
  const [showRestartModal, setShowRestartModal] = useState(false);
  const [isRestarting, setIsRestarting] = useState(false);
  const { isLoading, error, modpacksData, isAuthenticating, setIsAuthenticating, refreshData, showUsernameDialog, userSettings, isOnline } = useLauncher();
  const [showSetupWizard, setShowSetupWizard] = useState(false);
  const [setupChecked, setSetupChecked] = useState(false);
  const { withDelay } = useAnimation();
  const { t } = useTranslation();
  const launcherService = LauncherService.getInstance();
  useEffect(() => {
    if (setupChecked) return;

    // Check if configuration is missing (Default User "Player", Offline, No Connected Accounts)
    // We wait for initial load (isLoading false) or just check immediately since settings are sync form localStorage
    // But to be safe, we check if we have data or if the app is ready. 
    // Actually userSettings is available immediately.

    // If we have an override to force setup, we could check that too.

    const isConfigured = userSettings.microsoftAccount ||
      userSettings.discordAccount ||
      (userSettings.username && userSettings.username !== 'Player');

    // Check if onboarding is explicitly marked as completed
    const hasCompletedOnboarding = userSettings.onboardingCompleted === true;

    // Show wizard if NOT completed AND NOT already configured (for backward compatibility)
    if (!hasCompletedOnboarding && !isConfigured) {
      setShowSetupWizard(true);
    }
    setSetupChecked(true);
  }, [userSettings, setupChecked]);

  useEffect(() => {
    const checkForUpdatesOnStartup = async () => {
      if (launcherService.isTauriAvailable()) {
        try {
          console.log('Checking for updates on startup...');
          const update = await updateService.checkForUpdates();

          if (update.hasUpdate) {
            console.log('Update available:', update);
            setUpdateInfo(update);

            // Check if auto-update is enabled (default: true)
            const autoUpdateEnabled = launcherService.getUserSettings().autoUpdate !== false;

            // Auto-install stable releases if enabled, always show dialog for prereleases
            if (!update.isPrerelease && autoUpdateEnabled) {
              console.log('Auto-installing stable update...');
              try {
                await updateService.downloadAndInstallUpdate((progress, total) => {
                  setUpdateProgress({ current: progress, total });
                });
              } catch (error) {
                console.error('Auto-install failed, showing dialog instead:', error);
                setShowUpdateDialog(true);
              }
            } else {
              // Show dialog for prereleases or if auto-update is disabled
              console.log(update.isPrerelease ? 'Prerelease detected, showing dialog for manual approval' : 'Auto-update disabled, showing dialog');
              setShowUpdateDialog(true);
            }
          } else {
            console.log('No updates available');
          }
        } catch (error) {
          console.error('Failed to check for updates on startup:', error);
        }

        // Start automatic checking for future updates
        updateService.startAutomaticChecking();
      }
    };

    checkForUpdatesOnStartup();

    // Listen for restart failures
    const handleRestartFailed = () => {
      setShowRestartModal(true);
    };

    updateService.on('restart-failed', handleRestartFailed);

    // Cleanup on unmount
    return () => {
      updateService.stopAutomaticChecking();
      updateService.off('restart-failed', handleRestartFailed);
    };
  }, [updateService, launcherService]);

  const handleDownloadUpdate = async () => {
    if (!updateInfo || !updateInfo.hasUpdate) return;

    try {
      setIsInstallingUpdate(true);
      await updateService.downloadAndInstallUpdate((progress, total) => {
        setUpdateProgress({ current: progress, total });
      });
    } catch (error) {
      console.error('Failed to download and install update:', error);
    } finally {
      setIsInstallingUpdate(false);
    }
  };

  const handleCloseUpdateDialog = () => {
    setShowUpdateDialog(false);
  };

  const handleManualRestart = async () => {
    setIsRestarting(true);
    try {
      const platform = await invoke<string>('get_platform');

      if (platform === 'darwin') {
        // On macOS, relaunch() doesn't work reliably for signed apps
        // So we just exit - user will need to reopen the app manually
        // The update is already installed, so the new version will start
        await exit(0);
      } else {
        await relaunch();
      }
    } catch (error) {
      console.error('Failed to restart application:', error);
      setIsRestarting(false);
    }
  };

  const handleSectionChange = (newSection: string) => {
    if (newSection === activeSection) {
      // If clicking on the same section (like modpacks button while viewing modpack details),
      // reset the ModpacksPage to go back to the main list
      if (newSection === 'home') {
        setModpacksPageKey(prev => prev + 1);
      }
      if (newSection === 'explore') {
        setSelectedModpackId(null);
        setModpacksPageKey(prev => prev + 1);
      }
      return;
    }

    // Check for unsaved changes before allowing navigation
    if ((window as any).blockNavigation) {
      const shouldBlock = (window as any).blockNavigation();
      if (shouldBlock === false) {
        return; // Block navigation
      }
    }

    // If clicking on published-modpacks, navigate to the last remembered sub-section
    if (newSection === 'published-modpacks') {
      // If already in a sub-section, stay there
      if (activeSection === 'publish-modpack' || activeSection === 'edit-modpack') {
        return;
      }
      // Otherwise, navigate to the last remembered sub-section
      setIsTransitioning(true);
      withDelay(() => {
        // Restore selected modpack ID if we're going back to edit mode
        if (lastPublishedSection === 'edit-modpack' && lastSelectedModpackId) {
          setSelectedModpackId(lastSelectedModpackId);
        }
        setActiveSection(lastPublishedSection);
        withDelay(() => {
          setIsTransitioning(false);
        }, 50);
      }, 100);
      return;
    }

    // Remember the current section if leaving published-modpacks area
    if (activeSection === 'publish-modpack' || activeSection === 'edit-modpack' || activeSection === 'published-modpacks') {
      setLastPublishedSection(activeSection);
      // Remember the modpack ID if we're in edit mode
      if (activeSection === 'edit-modpack') {
        setLastSelectedModpackId(selectedModpackId);
      }
    }

    setIsTransitioning(true);
    withDelay(() => {
      setActiveSection(newSection);
      // Reset modpacks page when navigating to it and ensure data is loaded
      if (newSection === 'home') {
        setModpacksPageKey(prev => prev + 1);
        // If no launcher data is available, try to refresh
        if (!modpacksData && !isLoading) {
          refreshData();
        }
      }
      // Clear selected modpack when navigating to explore/my-modpacks from sidebar
      // This ensures we show the list view, not a specific modpack
      if (newSection === 'explore' || newSection === 'my-modpacks') {
        setSelectedModpackId(null);
      }
      withDelay(() => {
        setIsTransitioning(false);
      }, 50);
    }, 100);
  };

  const handleModpackNavigation = (section: string, modpackId?: string) => {
    // Check for unsaved changes before allowing navigation
    if ((window as any).blockNavigation) {
      const shouldBlock = (window as any).blockNavigation();
      if (shouldBlock === false) {
        return; // Block navigation
      }
    }

    const isSameSection = section === activeSection;
    const newModpackId = modpackId || null;

    // If it's the same section, just update the modpack ID without a full screen transition
    // The child components (ModpacksPage, MyModpacksPage) handle their own internal transitions
    if (isSameSection) {
      setSelectedModpackId(newModpackId);

      // Remember if navigating to a published-modpacks sub-section
      if (section === 'publish-modpack' || section === 'edit-modpack' || section === 'published-modpacks') {
        setLastPublishedSection(section);
        if (section === 'edit-modpack') {
          setLastSelectedModpackId(newModpackId);
        }
      }
      return;
    }

    setIsTransitioning(true);
    withDelay(() => {
      setSelectedModpackId(newModpackId);
      setActiveSection(section);

      // Remember if navigating to a published-modpacks sub-section
      if (section === 'publish-modpack' || section === 'edit-modpack' || section === 'published-modpacks') {
        setLastPublishedSection(section);
        // If entering edit mode, save the ID
        if (section === 'edit-modpack') {
          setLastSelectedModpackId(newModpackId);
        }
      }

      withDelay(() => {
        setIsTransitioning(false);
      }, 50);
    }, 100);
  };

  const renderContent = () => {
    switch (activeSection) {
      case 'home':
        return <HomePage onNavigate={handleModpackNavigation} />;
      case 'explore':
        return <ModpacksPage key={modpacksPageKey} initialModpackId={selectedModpackId || undefined} onNavigate={handleModpackNavigation} />;
      case 'my-modpacks':
        return <MyModpacksPage initialModpackId={selectedModpackId || undefined} onNavigate={handleModpackNavigation} />;
      case 'published-modpacks':
        return <PublishedModpacksPage onNavigate={handleModpackNavigation} />;
      case 'publish-modpack':
        return <PublishModpackForm onNavigate={handleModpackNavigation} />;
      case 'edit-modpack':
        return selectedModpackId ? (
          <EditModpackForm modpackId={selectedModpackId} onNavigate={handleModpackNavigation} />
        ) : (
          <PublishedModpacksPage onNavigate={handleModpackNavigation} />
        );
      case 'account':
        return <AccountPage />;
      case 'settings':
        return <SettingsPage onNavigationBlocked={() => { }} />;
      case 'about':
        return <AboutPage />;
      default:
        return <HomePage onNavigate={handleSectionChange} />;
    }
  };

  // Los componentes individuales (HomePage, etc.) ahora manejan su propio estado de carga
  // para permitir que la estructura de la app (Sidebar, etc.) aparezca instantáneamente.

  // Mostrar error crítico solo si no hay datos en absoluto
  if (error && !modpacksData && !isLoading) {
    return (
      <div className="flex h-screen bg-dark-900 text-white">
        <div className="flex-1 flex items-center justify-center">
          <div className="text-center max-w-md">
            <AlertTriangle className="w-12 h-12 text-red-500 mx-auto mb-4" />
            <h2 className="text-xl font-semibold mb-2">Error de Conexión</h2>
            <p className="text-dark-400 mb-4">{error}</p>
            <button
              onClick={() => window.location.reload()}
              className="btn-primary"
            >
              Reintentar
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <div className="flex h-screen bg-dark-900 text-white">
      <Sidebar
        activeSection={activeSection}
        onSectionChange={handleSectionChange}
      />
      <main className="flex-1 overflow-auto relative">
        {!isOnline && <OfflineBanner />}
        <div
          className={`h-full transition-all duration-75 ${isTransitioning
            ? 'opacity-0 scale-[0.98]'
            : 'opacity-100 scale-100'
            }`}
          style={{ transitionTimingFunction: 'cubic-bezier(0.2, 0, 0, 1)' }}
        >
          <Suspense fallback={
            <div className="flex h-full items-center justify-center">
              <RefreshCw className="w-8 h-8 animate-spin text-gray-400" />
            </div>
          }>
            {renderContent()}
          </Suspense>
        </div>
      </main>

      {/* Username Required Dialog for Offline Users */}
      {/* Username Required Dialog for Offline Users */}
      {showUsernameDialog && (
        <UsernameRequiredDialog />
      )}

      {/* Setup Wizard / Onboarding */}
      {showSetupWizard && (
        <SetupWizard onComplete={() => setShowSetupWizard(false)} />
      )}

      {/* Restart Modal */}
      {showRestartModal && (
        <div className="fixed inset-0 z-50 flex items-center justify-center p-4 bg-black/60 backdrop-blur-sm">
          <div className="relative w-full max-w-md bg-gray-900 border border-gray-700 rounded-2xl shadow-2xl p-8">
            <div className="flex flex-col items-center gap-4">
              <div className="p-3 rounded-xl bg-green-500/10 border border-green-500/20">
                <RefreshCw className="w-6 h-6 text-green-400" />
              </div>
              <h2 className="text-xl font-semibold text-white text-center">
                {t('update.updateReady')}
              </h2>
              <p className="text-gray-400 text-center text-sm">
                {t('update.restartToApply')}
              </p>
              <div className="flex gap-3 w-full mt-2">
                <button
                  onClick={() => setShowRestartModal(false)}
                  className="flex-1 px-4 py-2.5 bg-gray-800 hover:bg-gray-700 text-gray-300 rounded-xl font-medium transition-colors"
                >
                  {t('update.restartLater')}
                </button>
                <button
                  onClick={handleManualRestart}
                  disabled={isRestarting}
                  className="flex-1 px-4 py-2.5 bg-green-600 hover:bg-green-700 disabled:opacity-50 disabled:cursor-not-allowed text-white rounded-xl font-medium transition-colors flex items-center justify-center gap-2"
                >
                  {isRestarting ? (
                    <>
                      <RefreshCw className="w-4 h-4 animate-spin" />
                      {t('update.restarting')}
                    </>
                  ) : (
                    <>
                      <RefreshCw className="w-4 h-4" />
                      {t('update.restartNow')}
                    </>
                  )}
                </button>
              </div>
            </div>
          </div>
        </div>
      )}

      {/* Update Dialog */}
      {showUpdateDialog && updateInfo && (
        <UpdateDialog
          updateInfo={updateInfo}
          onClose={handleCloseUpdateDialog}
          onDownload={handleDownloadUpdate}
          isDownloading={isInstallingUpdate}
          downloadProgress={updateProgress}
        />
      )}
      {/* Bottom right so toasts never cover page headers; z-toast sits above modals
          (docs/design/diseno-visual.md §2.5). react-hot-toast defaults to 9999, so set it here. */}
      <Toaster
        position="bottom-right"
        reverseOrder={false}
        containerClassName="!z-toast lk-toaster"
        toastOptions={{
          className: '!bg-surface !text-fg border border-line',
          success: {
            iconTheme: {
              primary: tokens.success,
              secondary: tokens.surface,
            },
          },
          error: {
            iconTheme: {
              primary: tokens.danger,
              secondary: tokens.surface,
            },
          },
        }}
      />

      {/* Global Authentication Overlay */}
      <LoadingModal
        isOpen={isAuthenticating}
        message={t('auth.authenticating')}
        submessage={t('auth.pleaseWaitAuth')}
        onCancel={() => {
          invoke('stop_oauth_server').catch(console.error);
          setIsAuthenticating(false);
        }}
      />
    </div>
  );
}

function App() {
  const { t } = useTranslation();

  if (!isSupabaseConfigured) {
    return (
      <div className="flex h-screen bg-dark-900 text-white">
        <div className="flex-1 flex items-center justify-center p-4">
          <div className="text-center max-w-md p-8 bg-dark-800 rounded-2xl border border-red-900/50 shadow-2xl">
            <AlertTriangle className="w-16 h-16 text-red-500 mx-auto mb-6" />
            <h2 className="text-2xl font-bold mb-4 text-white">{t('errors.supabaseConfig.title')}</h2>
            <p className="text-dark-300 mb-6 leading-relaxed">
              <Trans i18nKey="errors.supabaseConfig.message">
                Missing Supabase environment variables. Please create a <code className="text-red-400 bg-red-900/30 px-2 py-1 rounded mx-1 font-mono text-sm">.env.local</code> file based on <code className="text-gray-400 bg-gray-800 px-2 py-1 rounded mx-1 font-mono text-sm">.env.example</code>.
              </Trans>
            </p>
            <button
              onClick={() => window.location.reload()}
              className="px-6 py-3 bg-red-600 hover:bg-red-700 text-white rounded-xl font-medium transition-colors w-full"
            >
              {t('errors.supabaseConfig.retry')}
            </button>
          </div>
        </div>
      </div>
    );
  }

  return (
    <LauncherProvider>
      <AnimationProvider>
        <AppContent />
      </AnimationProvider>
    </LauncherProvider>
  );
}

export default App;
