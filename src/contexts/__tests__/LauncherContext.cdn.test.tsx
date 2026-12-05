import { act, render, waitFor } from '@testing-library/react';
import { invoke } from '@tauri-apps/api/core';
import { createInstance } from 'i18next';
import { I18nextProvider } from 'react-i18next';
import toast from 'react-hot-toast';
import { afterEach, expect, it, vi } from 'vitest';
import en from '../../locales/en/common.json';
import es from '../../locales/es/common.json';
import LauncherService from '../../services/launcherService';
import { LauncherProvider, useLauncher } from '../LauncherContext';

vi.mock('react-hot-toast', () => ({ default: Object.assign(vi.fn(), { error: vi.fn(), success: vi.fn() }) }));
vi.mock('../../services/authService', () => ({
  default: { getInstance: () => ({
    shouldSyncDiscordRoles: async () => false,
    getDiscordAccount: async () => null,
    getSupabaseAccessToken: async () => null,
  }) },
}));
vi.mock('../../services/modpackManagementService', () => ({
  ModpackManagementService: { getInstance: () => ({ canManageModpacks: async () => ({ canManage: false }) }) },
}));
vi.mock('../../services/supabaseClient', () => ({
  supabase: { auth: {
    getSession: async () => ({ data: { session: null } }),
    onAuthStateChange: () => ({ data: { subscription: { unsubscribe: vi.fn() } } }),
  } },
  getUserProfile: async () => null,
}));
vi.mock('../../services/catalogSync', () => ({ watchCatalog: () => () => {} }));
vi.mock('../../services/discordPresence', () => ({
  showMenuPresence: vi.fn(), showPlayingPresence: vi.fn(), clearPresence: vi.fn(), playingNameFor: vi.fn(),
}));
vi.mock('../../utils/knownErrors', () => ({ initKnownErrors: async () => undefined, matchKnownError: () => null }));
vi.mock('../../components/FailedModsDialog', () => ({
  FailedModsDialog: ({ isOpen }: { isOpen: boolean }) => isOpen ? <div data-testid="pending-mods" /> : null,
}));

afterEach(() => {
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

it.each([
  ['es', 'updateModpack', 'CF_CDN_UNAUTHORIZED'],
  ['en', 'reinstallModpack', 'CF_CDN_UNAUTHORIZED'],
  ['en', 'repairModpack', 'CF_CDN_UNAUTHORIZED'],
  ['es', 'repairModpack', 'Failed to repair Minecraft: fixture repair error'],
] as const)('reports a rejected %s %s as a failed operation', async (language, action, backendError) => {
  vi.stubGlobal('__TAURI_INTERNALS__', {});
  const service = LauncherService.getInstance();
  const fixture = {
    id: 'fixture', name: 'Fixture', minecraftVersion: '1.20.1', modloader: 'forge',
    modloaderVersion: '47.4.0', urlModpackZip: 'fixture.zip',
  };
  vi.spyOn(service, 'getUserSettings').mockReturnValue({
    ...service.getUserSettings(), language, authMethod: 'offline', discordRichPresence: false,
  });
  vi.spyOn(service, 'loadSecureSettings').mockResolvedValue(undefined);
  vi.spyOn(service, 'applyAutomaticRamDefault').mockResolvedValue(undefined);
  vi.spyOn(service, 'runPreflight').mockResolvedValue([]);
  vi.spyOn(service, 'fetchModpacksData').mockResolvedValue({
    modpacks: [fixture],
  } as Awaited<ReturnType<typeof service.fetchModpacksData>>);
  const status = vi.spyOn(service, 'getModpackStatus').mockResolvedValue('outdated');
  vi.spyOn(service as unknown as {
    ensureModpackHasRequiredFields(_id: string): Promise<typeof fixture>;
  }, 'ensureModpackHasRequiredFields').mockResolvedValue(fixture);
  vi.mocked(invoke).mockImplementation(async command => {
    if (command === 'get_local_modpacks') return '[]';
    if (command === 'install_modpack_with_failed_tracking' || command === 'repair_minecraft') {
      throw new Error(backendError);
    }
    return undefined;
  });

  const i18n = createInstance();
  await i18n.init({ lng: language, resources: { en: { translation: en }, es: { translation: es } } });
  let context: ReturnType<typeof useLauncher>;
  function Probe() {
    context = useLauncher();
    return <span>{context.modpackStates.fixture?.status}</span>;
  }
  const view = render(<I18nextProvider i18n={i18n}><LauncherProvider><Probe /></LauncherProvider></I18nextProvider>);
  await waitFor(() => expect(view.getByText('outdated')).toBeInTheDocument());
  // The action must restore the previous status even if reading disk status also fails.
  status.mockRejectedValue(new Error('Status unavailable'));
  await act(async () => expect(await context[action]('fixture')).toBe(false));
  expect(view.getByText('outdated')).toBeInTheDocument();
  expect(vi.mocked(invoke)).toHaveBeenCalledWith(
    action === 'repairModpack' ? 'repair_minecraft' : 'install_modpack_with_failed_tracking',
    expect.anything(),
  );
  if (backendError === 'CF_CDN_UNAUTHORIZED') {
    expect(toast.error).toHaveBeenCalledWith((language === 'es' ? es : en).errors.reason.curseforgeCdnDenied);
  } else {
    expect(toast.error).toHaveBeenCalledWith(expect.stringContaining('fixture repair error'));
  }
  expect(toast.success).not.toHaveBeenCalled();
  expect(view.queryByTestId('pending-mods')).toBeNull();
});

async function renderTwoPacks() {
  vi.stubGlobal('__TAURI_INTERNALS__', {});
  const service = LauncherService.getInstance();
  vi.spyOn(service, 'getUserSettings').mockReturnValue({
    ...service.getUserSettings(), language: 'en', authMethod: 'offline', discordRichPresence: false,
  });
  vi.spyOn(service, 'loadSecureSettings').mockResolvedValue(undefined);
  vi.spyOn(service, 'applyAutomaticRamDefault').mockResolvedValue(undefined);
  vi.spyOn(service, 'runPreflight').mockResolvedValue([]);
  vi.spyOn(service, 'fetchModpacksData').mockResolvedValue({
    modpacks: ['first-pack', 'second-pack'].map(id => ({
      id, name: id, minecraftVersion: '1.20.1', modloader: 'forge',
      modloaderVersion: '47.4.0', urlModpackZip: 'fixture.zip',
    })),
  } as Awaited<ReturnType<typeof service.fetchModpacksData>>);
  const status = vi.spyOn(service, 'getModpackStatus').mockResolvedValue('not_installed');
  vi.mocked(invoke).mockImplementation(async command => command === 'get_local_modpacks' ? '[]' : undefined);
  const i18n = createInstance();
  await i18n.init({ lng: 'en', resources: { en: { translation: en } } });
  let context: ReturnType<typeof useLauncher>;
  function Probe() {
    context = useLauncher();
    return <><span data-testid="first">{context.modpackStates['first-pack']?.status}</span>
      <span data-testid="second">{context.modpackStates['second-pack']?.status}</span></>;
  }
  const view = render(<I18nextProvider i18n={i18n}><LauncherProvider><Probe /></LauncherProvider></I18nextProvider>);
  await waitFor(() => expect(view.getByTestId('second')).toHaveTextContent('not_installed'));
  return { view, service, status, context: () => context };
}

it('keeps the successful background install when a second pack is still installing and a status read fails', async () => {
  const { view, service, status, context } = await renderTwoPacks();
  let finishFirst!: (_files: []) => void;
  const firstPack = new Promise<[]>((resolve) => { finishFirst = resolve; });
  vi.spyOn(service, 'installModpackWithFailedTracking')
    .mockImplementation(async id => id === 'first-pack' ? firstPack : []);
  await act(async () => expect(await context().installModpack('first-pack')).toBe(true));
  expect(view.getByTestId('first')).toHaveTextContent('installing');

  status.mockRejectedValueOnce(new Error('INSTALL_IN_PROGRESS'));
  await act(async () => expect(await context().installModpack('second-pack')).toBe(true));
  await waitFor(() => expect(view.getByTestId('second')).toHaveTextContent('installed'));
  expect(view.getByTestId('first')).toHaveTextContent('installing');
  expect(toast.error).not.toHaveBeenCalled();
  expect(view.queryByTestId('pending-mods')).toBeNull();

  status.mockResolvedValue('installed');
  await act(async () => finishFirst([]));
  await waitFor(() => expect(view.getByTestId('first')).toHaveTextContent('installed'));
});

it.each([
  ['not_installed', 'installed'],
  ['error', 'installed'],
  ['outdated', 'outdated'],
] as const)('reports a selected-version install as successful when the status reads %s', async (observed, expected) => {
  const { view, service, status, context } = await renderTwoPacks();
  vi.spyOn(service, 'installModpackVersion').mockResolvedValue(undefined);
  status.mockResolvedValue(observed);
  await act(async () => expect(await context().installModpackVersion('second-pack', { version: '1' })).toBe(true));
  expect(view.getByTestId('second')).toHaveTextContent(expected);
  expect(toast.error).not.toHaveBeenCalled();
});
