/**
 * Known Errors System
 * 
 * Loads error patterns from remote JSON (with local fallback) and matches
 * them against error messages to provide user-friendly solutions.
 */

export interface KnownError {
    id: string;
    patterns: string[];
    canRetry: boolean;
    isAutoRetryable: boolean;
    en: {
        title: string;
        solution: string;
    };
    es: {
        title: string;
        solution: string;
    };
}

export interface KnownErrorsData {
    version: number;
    lastUpdated: string;
    errors: KnownError[];
}

// Remote URL for known errors JSON
const REMOTE_URL = 'https://raw.githubusercontent.com/LuminaKraft/LuminaKraftLauncher/main/known-errors.json';

// Cache for loaded errors
let cachedErrors: KnownError[] | null = null;
let cacheTimestamp: number = 0;
const CACHE_DURATION = 5 * 60 * 1000; // 5 minutes

// A ZIP the player picked to import is damaged (design §5.4, L-03). Only used for imports:
// the generic "eocd" entry tells the player to retry, which can't fix a file they chose.
// Kept out of LOCAL_FALLBACK so an install (download) error never gets this text.
const IMPORT_ZIP_CORRUPT: KnownError = {
    id: 'import_zip_corrupt',
    // Texts from JSZip (validation) and the Rust zip crate (install), checked against real broken files
    patterns: ['end of data reached', 'corrupted zip', "can't find end of central directory", 'could not find eocd', 'invalid zip archive'],
    canRetry: false,
    isAutoRetryable: false,
    en: { title: "Damaged ZIP", solution: "The selected ZIP is damaged or incomplete. Download it again or pick another file." },
    es: { title: "ZIP dañado", solution: "El ZIP elegido está dañado o incompleto. Descárgalo de nuevo o elige otro archivo." }
};

// The picked file names no modloader. Only imports produce this code.
const IMPORT_NO_MODLOADER: KnownError = {
    id: 'import_no_modloader',
    patterns: ['import_no_modloader'],
    canRetry: false,
    isAutoRetryable: false,
    en: { title: "Modpack Without a Modloader", solution: "This modpack does not say which modloader it needs (Forge, NeoForge, Fabric or Quilt), so it cannot be installed. Ask its author for a complete file or pick another one." },
    es: { title: "Modpack sin modloader", solution: "Este modpack no indica qué modloader necesita (Forge, NeoForge, Fabric o Quilt), así que no se puede instalar. Pide a su autor un archivo completo o elige otro." }
};

// Local fallback errors (in case remote fails)
const LOCAL_FALLBACK: KnownError[] = [
    {
        // A download could not be written: disk full, antivirus or permissions (not the network)
        id: 'preflight_disk_write',
        patterns: ['disk_write_error'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Could Not Save a File", solution: "A downloaded file could not be saved to disk. This is not a connection problem.\n\n1. Check there is free space on the disk\n2. Add an exclusion for the launcher folder in your antivirus\n3. Try again" },
        es: { title: "No se pudo guardar un archivo", solution: "Un archivo descargado no se pudo guardar en el disco. No es un problema de conexión.\n\n1. Comprueba que queda espacio libre en el disco\n2. Añade una exclusión para la carpeta del launcher en tu antivirus\n3. Vuelve a intentarlo" }
    },
    {
        id: 'preflight_disk_space',
        patterns: ['^preflight:disk_space$'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Not Enough Disk Space", solution: "There is not enough free space to install the modpack ({{detail}}).\n\n1. Free up space (Downloads folder, Recycle Bin, old games)\n2. Or move the launcher folder to another disk in Settings → Launcher folder" },
        es: { title: "Espacio en disco insuficiente", solution: "No hay espacio libre suficiente para instalar el modpack ({{detail}}).\n\n1. Libera espacio (carpeta Descargas, Papelera, juegos antiguos)\n2. O mueve la carpeta del launcher a otro disco en Ajustes → Carpeta del launcher" }
    },
    {
        id: 'preflight_java_damaged',
        patterns: ['^preflight:java_damaged$'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Java Was Removed", solution: "The Java that the launcher downloaded is incomplete: an antivirus probably quarantined it.\n\n1. Restore java.exe from your antivirus quarantine, or add an exception for the launcher folder\n2. Then press Retry: the launcher will download what is missing" },
        es: { title: "Java ha sido eliminado", solution: "El Java que descargó el launcher está incompleto: probablemente el antivirus lo puso en cuarentena.\n\n1. Restaura java.exe desde la cuarentena del antivirus, o añade una excepción para la carpeta del launcher\n2. Después pulsa Reintentar: el launcher descargará lo que falte" }
    },
    {
        id: 'preflight_tls_certificate',
        patterns: ['TLS_CERTIFICATE_ERROR', '^preflight:network_certificate$'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Secure Connection Rejected", solution: "The security certificate of a download server was not accepted, so nothing was downloaded.\n\n1. Check that the date and time of your computer are correct\n2. Disable HTTPS scanning in your antivirus, or try another network\n3. Click Retry" },
        es: { title: "Conexión segura rechazada", solution: "No se ha aceptado el certificado de seguridad de un servidor de descarga, así que no se ha descargado nada.\n\n1. Comprueba que la fecha y la hora del equipo son correctas\n2. Desactiva el análisis HTTPS del antivirus o prueba otra red\n3. Haz clic en Reintentar" }
    },
    {
        id: 'preflight_network_dns',
        patterns: ['^preflight:network_dns$'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Server Address Not Found", solution: "The launcher could not find the address of: {{detail}}.\n\n1. Check your internet connection\n2. If you use a VPN, proxy or custom DNS, try without it\n3. Click Retry" },
        es: { title: "No se encuentra el servidor", solution: "El launcher no ha podido localizar la dirección de: {{detail}}.\n\n1. Revisa tu conexión a internet\n2. Si usas una VPN, un proxy o un DNS propio, prueba sin él\n3. Haz clic en Reintentar" }
    },
    {
        id: 'preflight_network_refused',
        patterns: ['^preflight:network_refused$'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Connection Refused", solution: "The connection to {{detail}} was refused.\n\n1. If you use a proxy, check that it is running\n2. Check your firewall or antivirus\n3. Click Retry" },
        es: { title: "Conexión rechazada", solution: "Se ha rechazado la conexión con {{detail}}.\n\n1. Si usas un proxy, comprueba que está funcionando\n2. Revisa el firewall o el antivirus\n3. Haz clic en Reintentar" }
    },
    {
        id: 'preflight_network_timeout',
        patterns: ['^preflight:network_timeout$'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Server Not Responding", solution: "{{detail}} did not answer in time.\n\n1. Check your internet connection\n2. Wait a few minutes: the server may be busy\n3. Click Retry" },
        es: { title: "El servidor no responde", solution: "{{detail}} no ha respondido a tiempo.\n\n1. Revisa tu conexión a internet\n2. Espera unos minutos: puede que el servidor esté saturado\n3. Haz clic en Reintentar" }
    },
    {
        id: 'preflight_network_blocked',
        patterns: ['^preflight:network_blocked$'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: "Could Not Connect", solution: "The launcher could not connect to: {{detail}}.\n\n1. Check your internet connection\n2. Check your proxy, firewall or antivirus, or try another network\n3. Click Retry" },
        es: { title: "No se pudo conectar", solution: "El launcher no ha podido conectarse a: {{detail}}.\n\n1. Revisa tu conexión a internet\n2. Revisa el proxy, el firewall o el antivirus, o prueba otra red\n3. Haz clic en Reintentar" }
    },
    {
        id: 'crash_out_of_memory',
        patterns: ['^crash_cause:out_of_memory$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "Not Enough Memory", solution: "Minecraft ran out of RAM.\n\n1. Close the browser and other heavy programs\n2. In the modpack options, raise the RAM (or use the recommended value)\n3. If your PC has 8 GB or less, give Minecraft 4-5 GB, not more" },
        es: { title: "Memoria insuficiente", solution: "Minecraft se ha quedado sin RAM.\n\n1. Cierra el navegador y otros programas pesados\n2. En las opciones del modpack, sube la RAM (o usa el valor recomendado)\n3. Si tu PC tiene 8 GB o menos, da a Minecraft 4-5 GB, no más" }
    },
    {
        id: 'crash_wrong_java',
        patterns: ['^crash_cause:wrong_java$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "Wrong Java Version", solution: "A mod needs a newer Java than the one being used.\n\n1. In the modpack options, remove any custom Java path so the launcher uses its own\n2. Press Repair and try again" },
        es: { title: "Versión de Java incorrecta", solution: "Un mod necesita un Java más nuevo que el que se está usando.\n\n1. En las opciones del modpack, quita la ruta de Java personalizada para que el launcher use el suyo\n2. Pulsa Reparar y vuelve a intentarlo" }
    },
    {
        id: 'crash_jvm_args',
        patterns: ['^crash_cause:jvm_args$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "Java Profile Not Compatible", solution: "Your Java rejected the selected Java performance profile, so the game was started without it.\n\n1. In Settings (or in the modpack options), set the Java performance profile to \"Off\" or try another one\n2. The details below show what Java said" },
        es: { title: "Perfil de Java no compatible", solution: "Tu Java ha rechazado el perfil de rendimiento de Java elegido, así que el juego se ha abierto sin él.\n\n1. En Ajustes (o en las opciones del modpack), pon el perfil de rendimiento de Java en \"Desactivado\" o prueba otro\n2. Abajo tienes lo que respondió Java" }
    },
    {
        id: 'crash_duplicate_mods',
        patterns: ['^crash_cause:duplicate_mods$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "Duplicate Mods", solution: "The same mod is installed twice (usually an extra copy added by hand).\n\n1. Open the instance folder → mods\n2. Delete the extra copy you added, or press Repair" },
        es: { title: "Mods duplicados", solution: "Hay un mod instalado dos veces (normalmente una copia añadida a mano).\n\n1. Abre la carpeta de la instancia → mods\n2. Borra la copia que añadiste, o pulsa Reparar" }
    },
    {
        id: 'crash_missing_dependency',
        patterns: ['^crash_cause:missing_dependency$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "A Mod Is Missing", solution: "A mod needs another mod (or a different Forge version) that is not installed.\n\n1. Press Repair so the modpack files are checked again\n2. If you added mods by hand, remove them\n3. If it keeps happening, report it on Discord: the modpack may need an update" },
        es: { title: "Falta un mod", solution: "Un mod necesita otro mod (o otra versión de Forge) que no está instalado.\n\n1. Pulsa Reparar para volver a comprobar los archivos del modpack\n2. Si añadiste mods a mano, quítalos\n3. Si se repite, avisa en Discord: puede que el modpack necesite una actualización" }
    },
    {
        id: 'crash_mod_conflict',
        patterns: ['^crash_cause:mod_conflict$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "Mod Conflict", solution: "Two mods are not compatible with each other.\n\n1. If you added mods by hand, remove them and try again\n2. Otherwise press Repair\n3. If it keeps happening, report it on Discord with the crash report" },
        es: { title: "Conflicto entre mods", solution: "Dos mods no son compatibles entre sí.\n\n1. Si añadiste mods a mano, quítalos y vuelve a intentarlo\n2. Si no, pulsa Reparar\n3. Si se repite, avísanos en Discord con el crash report" }
    },
    {
        id: 'crash_graphics_driver',
        patterns: ['^crash_cause:graphics_driver$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "Graphics Driver Problem", solution: "Your graphics card driver could not start Minecraft.\n\n1. Update your graphics driver (NVIDIA, AMD or Intel website)\n2. On laptops, make the launcher use the dedicated GPU\n3. Restart the PC and try again" },
        es: { title: "Problema con el driver gráfico", solution: "El driver de tu tarjeta gráfica no pudo arrancar Minecraft.\n\n1. Actualiza el driver gráfico (web de NVIDIA, AMD o Intel)\n2. En portátiles, haz que el launcher use la gráfica dedicada\n3. Reinicia el PC y vuelve a intentarlo" }
    },
    {
        id: 'crash_corrupt_file',
        patterns: ['^crash_cause:corrupt_file$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: "Damaged Mod File", solution: "A mod file is damaged (an interrupted download or the antivirus).\n\n1. Press Repair\n2. If your antivirus quarantined files, restore them and add an exception for the launcher folder" },
        es: { title: "Archivo de mod dañado", solution: "Un archivo de mod está dañado (una descarga cortada o el antivirus).\n\n1. Pulsa Reparar\n2. Si el antivirus puso archivos en cuarentena, restáuralos y añade una excepción para la carpeta del launcher" }
    },
    {
        id: 'game_crashed',
        patterns: ['^game_crashed$'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: 'The Game Crashed', solution: 'Minecraft closed unexpectedly. This is usually caused by not enough RAM, an outdated graphics driver, or a mod conflict.\n\n1. Try again: sometimes it is a one-off\n2. Check the RAM assigned to the modpack in its settings\n3. Update your graphics drivers\n4. If it keeps happening, open the instance folder and send the latest file in \'crash-reports\' to support' },
        es: { title: 'El Juego se ha Cerrado', solution: 'Minecraft se ha cerrado de forma inesperada. Suele deberse a poca RAM, a drivers gráficos desactualizados o a un conflicto entre mods.\n\n1. Vuelve a intentarlo: a veces es algo puntual\n2. Revisa la RAM asignada al modpack en sus ajustes\n3. Actualiza los drivers de la tarjeta gráfica\n4. Si se repite, abre la carpeta de la instancia y envía a soporte el último archivo de \'crash-reports\'' }
    },
    {
        id: 'modpack_outdated',
        patterns: ['modpack_outdated'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: 'Update Required', solution: 'A new version of this modpack has been published. You need to update it before playing so your mods match the server.\n\nClose this window and press Update.' },
        es: { title: 'Actualización Necesaria', solution: 'Se ha publicado una nueva versión de este modpack. Tienes que actualizarlo antes de jugar para que tus mods coincidan con los del servidor.\n\nCierra esta ventana y pulsa Actualizar.' }
    },
    {
        id: 'update_incomplete',
        patterns: ['update_incomplete'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: 'Update Not Finished', solution: "The last update of this modpack was cancelled or failed half way, so it has mods from two versions. It won't start like that.\n\nOpen the modpack options and press 'Reinstall modpack' ('Repair' only fixes Minecraft, not the mods). Your worlds are kept." },
        es: { title: 'Actualización sin terminar', solution: 'La última actualización de este modpack se canceló o falló a medias, así que tiene mods de dos versiones. Así no se puede abrir.\n\nAbre las opciones del modpack y pulsa «Reinstalar modpack» («Reparar» solo arregla Minecraft, no los mods). Tus mundos se conservan.' }
    },
    {
        id: 'microsoft_session_expired',
        patterns: ['microsoft_session_expired'],
        canRetry: false,
        isAutoRetryable: false,
        en: { title: 'Microsoft Session Expired', solution: 'Your Microsoft session could not be renewed, so the game was not started (you would be kicked from the server).\n\n1. Go to Settings and sign out of your Microsoft account\n2. Sign in again with Microsoft\n3. Press Play again' },
        es: { title: 'Sesión de Microsoft Caducada', solution: 'No se pudo renovar tu sesión de Microsoft, así que no se ha abierto el juego (el servidor te expulsaría).\n\n1. Ve a Ajustes y cierra sesión en tu cuenta de Microsoft\n2. Vuelve a iniciar sesión con Microsoft\n3. Pulsa Jugar de nuevo' }
    },
    {
        id: 'microsoft_auth_unavailable',
        patterns: ['microsoft_auth_unavailable'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: 'Microsoft Unavailable', solution: 'Microsoft could not be reached to renew your session, so the game was not started. Your account stays signed in.\n\nCheck your internet connection and press Play again in a few minutes, or switch to offline mode.' },
        es: { title: 'Microsoft no disponible', solution: 'No se pudo contactar con Microsoft para renovar tu sesión, así que no se ha abierto el juego. Tu cuenta sigue conectada.\n\nRevisa tu conexión y pulsa Jugar de nuevo en unos minutos, o cambia al modo offline.' }
    },
    {
        id: 'curseforge_api',
        patterns: ['curseforge api'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: 'Cannot Reach CurseForge', solution: 'The mod list could not be downloaded from CurseForge, so nothing was installed or changed. Check your connection and click Retry.' },
        es: { title: 'No se Puede Conectar con CurseForge', solution: 'No se pudo descargar la lista de mods de CurseForge, así que no se ha instalado ni cambiado nada. Revisa tu conexión y haz clic en Reintentar.' }
    },
    {
        id: 'eocd',
        patterns: ['could not find eocd', 'invalid zip archive', 'zip.*corrupt'],
        canRetry: true,
        isAutoRetryable: true,
        en: { title: 'Corrupted Download', solution: 'The downloaded file is corrupted. Click Retry to download again.' },
        es: { title: 'Descarga Corrupta', solution: 'El archivo descargado está corrupto. Haz clic en Reintentar.' }
    },
    {
        id: 'os_error_32',
        patterns: ['os error 32', 'being used by another process', 'utilizado por otro proceso'],
        canRetry: true,
        isAutoRetryable: false,
        en: { title: 'File In Use', solution: 'Close Minecraft and any file explorer windows, then try again.' },
        es: { title: 'Archivo en Uso', solution: 'Cierra Minecraft y las ventanas del explorador, luego reintenta.' }
    },
    {
        id: 'decoding_response',
        patterns: ['error decoding response', 'failed to read chunk'],
        canRetry: true,
        isAutoRetryable: true,
        en: { title: 'Connection Error', solution: 'Network error during download. Click Retry.' },
        es: { title: 'Error de Conexión', solution: 'Error de red durante la descarga. Haz clic en Reintentar.' }
    },
    {
        id: 'mojang_connection',
        patterns: ['piston-meta.mojang.com', 'error sending request.*mojang', 'launchermeta.mojang.com'],
        canRetry: true,
        isAutoRetryable: true,
        en: { title: 'Cannot Connect to Mojang', solution: 'Check your internet connection and try again.' },
        es: { title: 'No se Puede Conectar con Mojang', solution: 'Revisa tu conexión a internet e inténtalo de nuevo.' }
    }
];

const isText = (v: unknown): v is string => typeof v === 'string' && v.length > 0;
const isTexts = (v: unknown): boolean =>
    typeof v === 'object' && v !== null && isText((v as { title?: unknown }).title) && isText((v as { solution?: unknown }).solution);

/**
 * Every installed launcher reads known-errors.json from main, so one bad entry there
 * (no `patterns`, a missing translation) used to throw inside the error handler of
 * every player. Entries that don't have the full shape are dropped.
 */
export function isValidKnownError(e: unknown): e is KnownError {
    if (typeof e !== 'object' || e === null) return false;
    const k = e as Partial<KnownError>;
    return isText(k.id)
        && Array.isArray(k.patterns) && k.patterns.length > 0 && k.patterns.every(isText)
        && typeof k.canRetry === 'boolean'
        && typeof k.isAutoRetryable === 'boolean'
        && isTexts(k.en) && isTexts(k.es);
}

/** Entries only this build knows how to raise: the remote copy never overrides them */
const LOCAL_ONLY_PREFIXES = ['crash_', 'preflight_'];

/**
 * Remote entries plus the local ones the remote copy lacks. Local `crash_*` and
 * `preflight_*` come first so a broad remote pattern can't hide them.
 */
export function mergeKnownErrors(remote: unknown, local: KnownError[]): KnownError[] {
    const valid = Array.isArray(remote) ? remote.filter(isValidKnownError) : [];
    const pinned = local.filter(e => LOCAL_ONLY_PREFIXES.some(p => e.id.startsWith(p)));
    const pinnedIds = new Set(pinned.map(e => e.id));
    const fromRemote = valid.filter(e => !pinnedIds.has(e.id));
    const remoteIds = new Set(fromRemote.map(e => e.id));
    return [...pinned, ...fromRemote, ...local.filter(e => !pinnedIds.has(e.id) && !remoteIds.has(e.id))];
}

/**
 * Fetch known errors from remote JSON using Tauri HTTP (bypasses CORS)
 */
async function fetchRemoteErrors(): Promise<KnownError[]> {
    try {
        // Use Tauri's fetch which bypasses CORS
        const { fetch: tauriFetch } = await import('@tauri-apps/plugin-http');

        const response = await tauriFetch(REMOTE_URL, {
            method: 'GET',
            headers: { 'Cache-Control': 'no-cache' }
        });

        if (!response.ok) {
            throw new Error(`HTTP ${response.status}`);
        }

        const data = await response.json() as Partial<KnownErrorsData>;
        const merged = mergeKnownErrors(data?.errors, LOCAL_FALLBACK);
        return merged;
    } catch (error) {
        console.warn('⚠️ Failed to fetch remote known errors, using local fallback:', error);
        return LOCAL_FALLBACK;
    }
}

/**
 * Get the list of known errors (with caching)
 */
export async function getKnownErrors(): Promise<KnownError[]> {
    const now = Date.now();

    // Return cached if still valid
    if (cachedErrors && (now - cacheTimestamp) < CACHE_DURATION) {
        return cachedErrors;
    }

    // Fetch fresh errors
    cachedErrors = await fetchRemoteErrors();
    cacheTimestamp = now;
    return cachedErrors;
}

/**
 * Match an error message against known error patterns (async version)
 * @param errorMessage The error message to check
 * @returns The matching KnownError or null if no match
 */
export async function matchKnownErrorAsync(errorMessage: string): Promise<KnownError | null> {
    if (!errorMessage) return null;

    const errors = await getKnownErrors();
    const lowerMessage = errorMessage.toLowerCase();

    for (const knownError of errors) {
        for (const pattern of knownError.patterns ?? []) {
            try {
                const regex = new RegExp(pattern, 'i');
                if (regex.test(lowerMessage)) {
                    return knownError;
                }
            } catch {
                // If regex is invalid, try simple includes
                if (lowerMessage.includes(pattern.toLowerCase())) {
                    return knownError;
                }
            }
        }
    }

    return null;
}

/**
 * Sync version that uses cached errors (for immediate matching)
 * Falls back to local errors if cache is empty
 */
export function matchKnownError(errorMessage: string): KnownError | null {
    if (!errorMessage) return null;

    const errors = cachedErrors || LOCAL_FALLBACK;
    const lowerMessage = errorMessage.toLowerCase();

    for (const knownError of errors) {
        for (const pattern of knownError.patterns ?? []) {
            try {
                const regex = new RegExp(pattern, 'i');
                if (regex.test(lowerMessage)) {
                    return knownError;
                }
            } catch {
                if (lowerMessage.includes(pattern.toLowerCase())) {
                    return knownError;
                }
            }
        }
    }

    return null;
}

/**
 * Initialize the known errors cache (call on app startup)
 */
export async function initKnownErrors(): Promise<void> {
    await getKnownErrors();
}

/**
 * Match an error from importing a local ZIP. Checks the damaged-ZIP entry first so the
 * generic download-corruption entry (which says "retry") doesn't win for a file the player chose.
 */
export function matchImportError(errorMessage: string): KnownError | null {
    if (!errorMessage) return null;
    const lowerMessage = errorMessage.toLowerCase();
    if (IMPORT_ZIP_CORRUPT.patterns.some(p => lowerMessage.includes(p))) {
        return IMPORT_ZIP_CORRUPT;
    }
    if (IMPORT_NO_MODLOADER.patterns.some(p => lowerMessage.includes(p))) {
        return IMPORT_NO_MODLOADER;
    }
    return matchKnownError(errorMessage);
}
