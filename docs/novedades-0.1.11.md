# Novedades de la 0.1.11

Todo lo que cambia entre la 0.1.10 (mayo de 2026) y la 0.1.11 (beta `v0.1.11-beta.1`,
publicada el 2026-12-01). 106 commits, unos 140 archivos. La versión para jugadores, más
corta y en inglés, está en `CHANGELOG.md`.

Leyenda: ✅ probado en la app · 🧪 solo con tests · ⏳ sin probar (necesita producción).

## 1. Instalar y actualizar modpacks

| Novedad | Dónde | Estado |
|---|---|---|
| **Cancelar** una instalación o actualización. Una primera instalación cancelada borra su carpeta y vuelve a la lista | `launcher.rs` (`install_modpack_cancellable`, `cancel_install`), `ModpackActions.tsx`, `MyModpacksPage.tsx` | ✅ |
| **Comprobación previa**: 3 GB libres, Java no en cuarentena, servidores de descarga accesibles | `preflight.rs`, `knownErrors.ts` (`preflight_*`) | 🧪 |
| **Descargas robustas**: reanudar con `Range`, reintentos con espera creciente, `Retry-After`, conexiones colgadas, espejos de reserva | `utils/downloader.rs`, `utils/net.rs`, `parallel_download.rs` | 🧪 |
| **Copias de `saves/`** antes de actualizar o reinstalar (3 últimas) y restaurar | `world_backup.rs`, `WorldBackups.tsx`, `utils/worldBackups.ts` | ✅ |
| **La RAM elegida se conserva** al actualizar o reparar | `launcher.rs`, `utils/ram.ts`, `ProfileOptionsModal.tsx` | ✅ |
| **Subir a mano los mods que no se descargan**, verificados con el hash de CurseForge | `curseforge/manual_mods.rs`, `FailedModsDialog.tsx` | 🧪 |
| Los mods que añade el jugador **no se borran** al actualizar | `curseforge/processor.rs`, `modrinth/processor.rs` | 🧪 |
| `options.txt` y `servers.dat` solo en la primera instalación | `extraction.rs` | 🧪 |
| Shaders de CurseForge a `shaderpacks/`; `.JAR` en mayúsculas; hashes sin distinguir mayúsculas | `curseforge/*` | 🧪 |
| **Un solo flujo** para instalar, actualizar, cambiar de versión e importar ZIP; sin instalaciones dobles | `LauncherContext.tsx`, `launcherService.ts` | 🧪 |
| **Actualizar** un modpack a una versión nueva | — | ⏳ |

## 2. Modpacks importados desde archivo

| Novedad | Dónde | Estado |
|---|---|---|
| Reparar y Reinstalar funcionan (Reinstalar pide el archivo otra vez) y el modpack sigue jugable | `utils/importedModpack.ts`, `ProfileOptionsModal.tsx`, `launcher.rs` | ✅ |
| No se pide nada a Supabase al abrir uno | `MyModpacksPage.tsx`, `LauncherContext.tsx` | ✅ |
| Un ZIP dañado se explica en su propia ventana | `knownErrors.ts` (`import_zip_corrupt`), `MyModpacksPage.tsx` | ✅ |
| Cancelar no sale como error en la consola | `launcherService.ts`, `LauncherContext.tsx` | ✅ |

## 3. Jugar

| Novedad | Dónde | Estado |
|---|---|---|
| **Diálogo de crash** con causa probable (memoria, Java, mods duplicados, dependencias, driver, archivo dañado) y regla de "menos de 60 s" | `minecraft.rs` (`diagnose_crash`), `KnownErrorModal.tsx` | ✅ |
| **Java Temurin** opcional, global o por modpack, descargado al momento | `java_runtime.rs`, `JavaRuntimeSettings.tsx`, `utils/javaRuntime.ts` | ✅ |
| **Perfiles de JVM** (apagados por defecto); un perfil incompatible se apaga desde el error | `jvm_flags.rs`, `utils/jvmProfile.ts` | ✅ |
| **Esconder el launcher al jugar** (bandeja del sistema) | `tray.rs` | ✅ |
| **Discord Rich Presence**: "En el menú" / "Jugando a <modpack>" con logo | `discord_presence.rs`, `services/discordPresence.ts` | ✅ |
| Menos CPU: consola del juego por lotes y progreso cada 250 ms | `log_batch.rs`, `hooks/useBatchedLogs.ts`, `utils/progressThrottle.ts` | ✅ |
| Sesión de Microsoft caducada: aviso en vez de jugar sin conexión | `authService.ts`, `utils/microsoftAuthError.ts` | 🧪 |
| Modpack desactualizado: hay que actualizar antes de jugar | `launcher.rs`, `knownErrors.ts` | 🧪 |
| Botón Detener fiable; sin lanzamientos dobles | `minecraft.rs`, `LauncherContext.tsx` | 🧪 |

## 4. Ajustes, soporte y seguridad

| Novedad | Dónde | Estado |
|---|---|---|
| **RAM automática** la primera vez (mitad de la RAM, entre 2 y 8 GB) | `utils/ram.ts` | 🧪 |
| **Elegir la carpeta de datos** del launcher | `paths.rs`, `DataLocationSettings.tsx` | 🧪 |
| **`launcher.log`** con motivo de cierre; **copiar/compartir censurado** | `log_file.rs`, `share_log.rs`, `SupportLogs.tsx`, `ShareLogButton.tsx`, `utils/redactionSummary.ts` | ✅ |
| Tokens de Microsoft en el **llavero del sistema** | `secure_store.rs` | 🧪 |
| Login: uno a la vez, caduca a los 10 min; callback solo de `luminakraft.com` | `oauth.rs`, `authService.ts` | ⏳ |
| Se valida el id del modpack al leer logs y archivos | `filesystem.rs`, `main.rs` | 🧪 |
| Integridad: rutas de Windows, antivirus, recursos y rutas protegidas | `modpack/integrity.rs`, `utils/protectedPaths.ts`, `IntegrityErrorModal.tsx` | 🧪 |
| El auto-update espera a que no haya instalaciones | `updateService.ts` | 🧪 |
| Peticiones con límite de 30 s y catálogo en caché | `supabaseClient.ts`, `utils/periodicRefresh.ts` | ⏳ |
| "Publicar modpacks" solo para admins y partners | `PublishedModpacksPage.tsx`, `ModpacksPage.tsx` | ⏳ |

## 5. Diseño y textos

| Novedad | Dónde | Estado |
|---|---|---|
| Componentes `Button`, `IconButton`, `Modal`, `ErrorMessage`; 12 ventanas pasan a `Modal`; un solo `ConfirmDialog` | `components/Common/*` | ✅ |
| Colores y tokens unificados, foco visible, avisos abajo a la derecha, "reducir movimiento" | `tailwind.config.js`, `App.css`, `AnimationContext.tsx` | ✅ |
| Pantallas pasadas al diseño: barra lateral, Inicio, Explorar, Detalle, Mis modpacks, Cuenta, Ajustes, Acerca de | varias | ✅ |
| Asistente de primer inicio en azul de marca y accesible | `SetupWizard.tsx` | ✅ (navegador) |
| 30 traducciones nuevas, mayúsculas en castellano, nombres claros en Ajustes, año del © | `locales/*`, `known-errors.json`, `knownErrors.ts` | ✅ |

## 6. Conocido y pendiente

- "IPC custom protocol failed…" en la release: probablemente falta `ipc: http://ipc.localhost` en `connect-src` de la CSP (`tauri.conf.json`).
- El workflow que regenera `TROUBLESHOOTING*.md` falla siempre: el bot no tiene permiso para subir a `main`.
- La descripción automática de las versiones en GitHub no saca las novedades del CHANGELOG (el lector de `generate-release-description.cjs` busca otro formato).
- Pruebas con producción: `docs/pruebas-produccion.md`.
