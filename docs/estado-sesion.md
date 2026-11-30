# Estado del trabajo en el launcher (2026-11-29)

Resumen para retomar después de `/clear`. El informe original es `docs/revision-lanzamiento.md`.

## Contexto

- El dueño va a abrir un servidor de Minecraft para jugadores **premium y no premium**. Por eso el login de Microsoft **no** debe ser obligatorio.
- **No tiene acceso a la base de datos (Supabase).** No hay que sacar ese tema. Se trabaja solo en el código del launcher (Rust + React).
- La carpeta era un ZIP sin git. El 2026-11-30 se creó un repositorio git **local** (sin remoto): el primer commit guarda el proyecto con todo lo hecho hasta esa fecha. No está conectado al repo de GitHub del compañero.
- Rust está instalado en `C:\Users\mokik\.cargo\bin`. En Git Bash hay que hacer `export PATH="/c/Users/mokik/.cargo/bin:$PATH"`.
- Invitación de Discord actual: `https://discord.gg/5wwpdpu83K` (ya cambiada en todo el launcher).

## Hecho y comprobado

Del informe:
- **Bloqueantes:** 🔴 del 1 al 7. El 🔴-8 es de la base de datos y queda fuera.
- **Importantes:** todos menos 🟠-5 (descartado: el servidor acepta no premium).

| Área | Qué se hizo | Dónde |
|---|---|---|
| Sesión de Microsoft | Ya no lanza en modo offline sin avisar; muestra "Sesión caducada" | `src-tauri/src/minecraft.rs` (get_auth_method_with_validation) |
| CurseForge | Si falla un lote, la instalación se para sin borrar nada | `modpack/curseforge/downloader.rs` |
| Reintentos | Todos tienen límite (unos 100 s de red, 5 por hash) | curseforge/modrinth `downloader.rs`, `launcher.rs` |
| Descargas | Corte por inactividad, `.part`, reintento por archivo | `utils/downloader.rs`, `parallel_download.rs` |
| Errores de red | Se detectan de verdad, mirando la causa del error | `utils/net.rs` |
| Extracción y copia | Ya no ignoran errores | `modpack/extraction.rs`, `*/manifest.rs` |
| Mods fallidos | Subida manual verificada con el hash de CurseForge | `modpack/curseforge/manual_mods.rs`, `FailedModsDialog.tsx` |
| Actualización del modpack | "Actualizar" es obligatorio; aviso propio en vez del de anti-trampas | `ModpackActions.tsx`, `main.rs` (flag `outdated`) |
| Doble clic | Ni doble instalación ni doble lanzamiento | `launcher.rs` (InstallGuard), `minecraft.rs` (LaunchGuard), `LauncherContext.tsx` |
| Detener | Mata el juego por PID sin bloquearse | `minecraft.rs` (RUNNING_PIDS) |
| Cancelar | Botón Cancelar; la tarea se aborta | `launcher.rs` (install_modpack_cancellable, cancel_install), `ModpackActions.tsx` |
| Crash | Diálogo "El juego se ha cerrado" con código y crash report | `minecraft.rs` (watch_game_exit), `LauncherContext.tsx` |
| Log | `launcher.log` y `launcher.old.log` en release; botón en Ajustes → Soporte | `src-tauri/src/log_file.rs`, `SettingsPage.tsx` |
| Errores | Todas las acciones muestran mensajes amigables y traducidos | `LauncherContext.tsx` (presentActionError), `utils/knownErrors.ts`, `known-errors.json` |
| Login de Microsoft | Cada error de login tiene su explicación | `utils/microsoftAuthError.ts`, `SetupWizard.tsx`, `MicrosoftAuth.tsx` |
| Integridad | Rutas de Windows; antivirus ≠ "manipulación"; se guarda la lista de archivos en todos los packs | `modpack/integrity.rs`, `launcher.rs` |
| Mods del jugador | Ya no se borran al actualizar | `launcher.rs` (integridad para todos los packs) |
| Auto-update del launcher | Espera a que no haya ninguna instalación en curso | `services/updateService.ts`, `LauncherContext.tsx` |
| Seguridad | CSP con Discord, Modrinth y GitHub; el login solo acepta `luminakraft.com` | `tauri.conf.json`, `oauth.rs` |
| CI y updater | URLs con versión, sin manifiesto vacío, comprobación de versiones | `latest.json`, `.github/workflows/build-and-release.yml` |
| Idiomas (🟠-2) | Rust devuelve los errores en inglés con códigos (`INSTALL_IN_PROGRESS`, `INVALID_MODPACK`, `MANUAL_MODS_REJECTED`, `NO_DOWNLOAD_FILE`…); la interfaz los traduce. Lista de integridad y mods rechazados traducidos | `utils/backendMessages.ts`, `IntegrityErrorModal.tsx`, `FailedModsDialog.tsx`, `LauncherContext.tsx` |
| Mejoras 🟡 de instalación | Espacio libre (3 GB) antes de instalar; loader registrado por MC + loader + versión; shaders de CurseForge a `shaderpacks/`; `options.txt`/`servers.dat` solo en la primera instalación; `.JAR` en mayúsculas; ZIP temporal siempre borrado; hashes sin distinguir mayúsculas; permiso de ejecución de Java en Linux/Mac | `launcher.rs`, `meta.rs`, `curseforge/downloader.rs`, `*/manifest.rs`, `modpack/mod.rs`, `parallel_download.rs` |
| Mejoras 🟡 de login y seguridad | `setSession` esperado (máx. 10 s); un solo login a la vez y caduca a los 10 min (frontend y servidor local); cerrar Microsoft no cierra LuminaKraft; `get_file_as_data_url` solo imágenes del launcher; `open_url` solo http(s); con mods propios permitidos se siguen comprobando resource packs y rutas protegidas | `authService.ts`, `oauth.rs`, `MicrosoftAuth.tsx`, `main.rs`, `integrity.rs` |
| Mejoras 🟡 de interfaz | Peticiones de datos con límite de 30 s y catálogo guardado como respaldo; sin volver a versiones antiguas en modpacks oficiales/partner; Jugar/Actualizar en las tarjetas de Inicio y Explorar; un solo comprobador de actualizaciones; Discord se sincroniza después del catálogo; reintentar tras un fallo no gasta el límite de descargas | `supabaseClient.ts`, `launcherService.ts`, `VersionsSection.tsx`, `ModpackCard.tsx`, `ModpackActions.tsx`, `Sidebar.tsx`, `updateService.ts`, `LauncherContext.tsx` |
| Mejoras 6, 7, 8 y 9 de la lista | RAM por defecto = mitad del PC (2-8 GB) solo en la primera ejecución + avisos si no cabe; "Modpacks publicados" solo para admin/partner (Importar ZIP sigue visible); tokens de Microsoft en el Administrador de credenciales (Windows/Mac) y en el llavero de Linux (Secret Service; sin llavero sigue en localStorage), migración automática; carpeta de datos elegible en Ajustes (copia primero, aplica al reiniciar, la antigua se conserva) | `utils/ram.ts`, `Sidebar.tsx`, `secure_store.rs`, `launcherService.ts`, `paths.rs`, `DataLocationSettings.tsx` |
| Mejoras 1, 2 y 4 de la lista | Comprobación antes de instalar/actualizar (disco, Java en cuarentena, servidores accesibles) con mensaje y solución; descargas que se reanudan (`Range`), espera creciente, `Retry-After` y servidor de reserva (CurseForge `mediafilez`, URLs extra de Modrinth); diagnóstico del crash (crash report + `latest.log`: memoria, Java, mods duplicados, dependencias, conflictos, driver, archivo dañado) y regla de 60 s | `preflight.rs`, `utils/downloader.rs`, `minecraft.rs` (diagnose_crash), `knownErrors.ts`, `known-errors.json`, `LauncherContext.tsx` |
| Rutas protegidas (🟠-16) | Se ignoran siempre `config` entera, `saves`, `logs`, minimapas, `options.txt`, etc. Un archivo suelto dentro de `config/` se permite con aviso. El formulario del creador rechaza las rutas bloqueadas | `integrity.rs` (sanitize_protected_paths), `utils/protectedPaths.ts`, `PublishModpackForm.tsx`, `EditModpackForm.tsx` |
| Ideas nuevas (2026-11-30) | Esconder en la bandeja al jugar (apagado por defecto; sin probar con el juego); Discord Rich Presence (encendido por defecto; no hace nada hasta poner `DISCORD_APP_ID`); "Compartir log" sube `latest.log` a mclo.gs tras confirmar, oculta la carpeta de usuario y recorta a 24.000 líneas / 9 MiB (subida real probada) | `tray.rs`, `discord_presence.rs`, `share_log.rs`, `services/discordPresence.ts`, `Common/ShareLogButton.tsx`, `KnownErrorModal.tsx`, `LogsSection.tsx`, `SettingsPage.tsx` |

## Cómo comprobar

```bash
npm run lint && npm run test            # 64 tests
cd src-tauri && cargo check && cargo test   # 41 tests (+4 ignorados: 2 e2e, llavero real y red real) (+2 ignorados, de extremo a extremo)
# E2E con un modpack real de Modrinth (descarga ~30 MB si Minecraft está en caché):
LK_E2E_MRPACK_URL="https://cdn.modrinth.com/data/1KVo5zza/versions/2ZbcYfCj/Fabulously.Optimized-5.4.1.mrpack" \
LK_E2E_LOADER_VERSION="0.14.23" cargo test e2e_ -- --ignored --nocapture --test-threads=1   # una detrás de otra: comparten la instancia de prueba
```

- `cargo clippy -- -D warnings` da **47 avisos que ya estaban antes**. Ninguno es de estos cambios.
- Las pruebas de extremo a extremo instalan en `%APPDATA%\LKLauncher` con el id `lk-selftest` y se borran al terminar. **No hay que tocar** la instancia `a0d057cc-…` (One Piece World 2, del dueño).

## Sin probar

- Interfaz (React) y abrir el juego de verdad: diálogo de crash, Detener, Cancelar desde el botón.
- Login con Microsoft y con la web.
- El workflow de CI en GitHub.
- Para probar la app hace falta `.env.local` con `VITE_SUPABASE_URL` y `VITE_SUPABASE_ANON_KEY`, que el dueño no tiene.

## Pendiente

1. **Lista de 9 mejoras guardada:** `docs/pendientes-mejoras.md`. Tiene sus propias reglas: primero un plan y esperar el OK.
2. Del informe (🟡), hechas el 2026-11-29: 1, 3, 4, 5, 6, 7, 8, 10, 11, 12, 13, 16, 17, 19, 20, 22, 23 y 24 (ver tabla de abajo).
   - 2, 9, 15 y 18 (también en la lista de 9): hechas con tu OK, ver la fila "Mejoras 6, 7, 8 y 9" de la tabla.
   - **Solo se arreglan en el servidor:** 14 (clave HMAC pública) y la parte de servidor de 24. Están en `docs/prompt-base-de-datos.md`.
   - **21, versión segura (2026-11-29):** quitados los comandos `install_modpack` (viejo, sin bloqueo ni integridad) e `install_modpack_with_shared_storage` (sin uso). Los que quedan (`install_modpack_with_minecraft`, `install_modpack_with_failed_tracking`, `install_modpack_from_local_zip`) usan `run_install` + `install_progress_emitter` en `main.rs`; Importar ZIP ahora también tiene el bloqueo de doble instalación (y el backend admite cancelarlo). Comprobación: instalar, actualizar, cambiar de versión e importar un ZIP con la app abierta y ver que la barra de progreso avanza.
3. Base de datos y seguridad (🔴-8 y `docs/seguridad-ataques.md`): prompt para tu compañero en `docs/prompt-base-de-datos.md`.
4. Antes de publicar:
   - actualizar `CHANGELOG.md`;
   - sacar la versión con `npm run release:patch`;
   - hacer una prueba manual con `npm run tauri:dev-stable`.
