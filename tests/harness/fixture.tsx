import { createRoot } from 'react-dom/client';
import { Toaster } from 'react-hot-toast';
import { createInstance } from 'i18next';
import { I18nextProvider } from 'react-i18next';

const originalFetch = globalThis.fetch.bind(globalThis);
globalThis.fetch = (input, config) => {
    const url = new URL(input instanceof Request ? input.url : String(input), location.href);
    if (url.origin !== location.origin && url.origin !== 'http://ipc.localhost') {
        return Promise.reject(new Error('Fixture outbound request refused'));
    }
    return originalFetch(input, config);
};

const { invoke } = await import('@tauri-apps/api/core');
const identity = await invoke<string>('harness_identity');
if (!identity.startsWith('LK_LOCAL_TEST_HARNESS_V1:')) throw new Error('Wrong native fixture');
const forbidden = await invoke('plugin:updater|check').then(() => false, () => true);
if (!forbidden) throw new Error('Fixture exposes an unregistered capability');

const { default: LauncherService } = await import('../../src/services/launcherService');
const { default: AuthService } = await import('../../src/services/authService');
const { ModpackManagementService } = await import('../../src/services/modpackManagementService');
const { LauncherProvider, useLauncher } = await import('../../src/contexts/LauncherContext');
const { default: en } = await import('../../src/locales/en/common.json');
const { default: es } = await import('../../src/locales/es/common.json');
const service = LauncherService.getInstance();
const settings = { ...service.getUserSettings(), authMethod: 'offline', discordRichPresence: false };
const catalog = {
    modpacks: ['fixture', 'second'].map(id => ({
        id, name: id, version: '2', description: '', minecraftVersion: '1.20.1',
        modloader: 'forge', modloaderVersion: '47.4.0', urlModpackZip: 'fixture.zip',
    })),
};
let rejectFirst: ((_error: Error) => void) | undefined;
let nativeSecond = '';
const nativeRead = service.getModpackStatus.bind(service);
Object.assign(service, {
    modpacksData: catalog,
    getUserSettings: () => settings,
    loadSecureSettings: async () => {},
    applyAutomaticRamDefault: async () => {},
    runPreflight: async () => [],
    fetchModpacksData: async () => catalog,
    installModpackWithFailedTracking: async (id: string) => {
        if (id === 'fixture') await new Promise<never>((_, reject) => { rejectFirst = reject; });
        return [];
    },
    getModpackStatus: async (id: string) => {
        const status = await nativeRead(id);
        if (id === 'second') nativeSecond = status;
        return status;
    },
});
Object.assign(AuthService.getInstance(), {
    shouldSyncDiscordRoles: async () => false,
    getDiscordAccount: async () => null,
    getSupabaseAccessToken: async () => null,
});
Object.assign(ModpackManagementService.getInstance(), {
    canManageModpacks: async () => ({ canManage: false, role: null }),
});

const i18n = createInstance();
await i18n.init({ lng: 'en', resources: { en: { translation: en }, es: { translation: es } } });

Object.assign(window, {
    fixture: {
        identity,
        verifyRead: async () => { await service.getModpackStatus('second'); return nativeSecond; },
        reject: (reason: string) => {
            if (!rejectFirst) throw new Error('First operation has not reached the fixture');
            rejectFirst(new Error(reason));
        },
        setLocale: (locale: string) => i18n.changeLanguage(locale),
    },
});

function Fixture() {
    const launcher = useLauncher();
    return <main>
        <h1>LuminaKraft Launcher · isolated fixture</h1>
        {catalog.modpacks.map(pack => <p key={pack.id}>
            <strong id={pack.id + '-state'}>{launcher.modpackStates[pack.id]?.status}</strong>
            <button type="button" id={'install-' + pack.id} onClick={() => void launcher.installModpack(pack.id)}>
                Install {pack.name}
            </button>
        </p>)}
    </main>;
}

createRoot(document.getElementById('root')!).render(<I18nextProvider i18n={i18n}><LauncherProvider>
    <Fixture /><Toaster toastOptions={{ duration: 2000 }} />
</LauncherProvider></I18nextProvider>);
