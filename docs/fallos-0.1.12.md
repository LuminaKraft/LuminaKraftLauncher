# Fallos encontrados en la 0.1.11 (para la 0.1.12)

Revisión del 2026-12-01 con 4 revisores EGM (solo lectura) sobre todo lo de
`docs/novedades-0.1.11.md`: instalación en Rust, juego y soporte en Rust, flujos del
frontend y diseño general. Los repetidos entre revisores están juntos.

**Verificado** = comprobado leyendo el código en la sesión principal. El resto lo
comprobó el revisor con `archivo:línea`, pero hay que confirmarlo antes de arreglarlo.

## Estado (2026-12-01, rama `fix/0.1.11-beta2`, para la beta 2)

| Estado | Números |
|---|---|
| ✅ Arreglado | 1, 2, 3, 4, 5, 6, 7, 8, 9, 12, 13, 14, 15, 16, 17, 18, 19, 22, 23 |
| ✅ Arreglado (A + B) | **20**: official/partner/protegido sin `integrity` → pide Reparar (ya no se recalcula en silencio); con conexión se usa la categoría del servidor, no la de `instance.json`. No se firmó `category` aparte (paso C): no protege lo editado antes y la clave va en el binario. No es un anti-cheat |
| 🟨 Parcial | **11**: el lock se toma antes del `spawn`, una actualización cancelada o fallida marca la instancia (`.lk-update-incomplete`) y pide Reparar antes de jugar; la extracción en curso sigue sin poder abortarse (se reintenta el borrado). **21**: el `Origin` validado se devuelve (`www.` funciona); el nonce de un solo uso necesita cambios en luminakraft.com |
| ⏸️ Sin tocar (decidido) | **10**: el canal de prereleases depende de `main/latest.json` |

Menores: todos hechos (✅ abajo) salvo el orden de las líneas de consola, que viene de la
librería `event-emitter-rs` de Lyceris (un hilo por línea); ahora hay un solo listener en
vez de dos.

### Probado en la app de escritorio (2026-12-01)

- ✅ Actualización sin terminar: no deja jugar y manda a «Reinstalar modpack» (antes decía Reparar, que solo arregla Minecraft: corregido).
- ✅ Crash (Java cerrado a la fuerza): diálogo con código de salida, sin culpar a un `latest.log` viejo.
- ✅ Detener mientras arranca: el juego no se abre y la tarjeta vuelve a «Jugar» sin error.
- ✅ Carpeta de datos: rechaza una carpeta con datos de otro launcher sin quedarse bloqueado; con la carpeta guardada desaparecida usa la de por defecto y avisa.
- ✅ Importar el mismo `.mrpack` dos veces: el botón queda bloqueado mientras importa y el modpack sale una sola vez.
- ✅ Discord: «Jugando a…», se quita al apagarlo jugando y no vuelve a «En el menú» al cerrar el juego.
- Sin probar: mover la carpeta de datos de verdad (copiaría los datos reales) y el nonce del login.

## 🔴 Urgente: puede afectar ya a quien pruebe la beta

| # | Fallo | Dónde | Escenario | Arreglo | |
|---|---|---|---|---|---|
| 1 | **Se borran los mods del jugador** en la primera actualización de un modpack instalado con la 0.1.10 | `launcher.rs:249-252`, `curseforge/processor.rs:141-151`, `modrinth/processor.rs:131-140` | Pack de comunidad o importado + mods propios → actualizar a 0.1.11 → actualizar el pack: sus mods desaparecen. También si falla el cálculo de integridad (`launcher.rs:602-605`) | Sin `integrity` y sin ser official/partner: no hacer la limpieza "legacy" | Verificado |
| 2 | **Los shaders bloquean el lanzamiento** de packs official/partner de CurseForge | `curseforge/processor.rs:125-126`, `integrity.rs:192-197`, `:345` | `shaderpacks/x.zip` entra en la lista firmada pero no se vuelve a calcular → "archivo que falta" → no deja jugar | Dejar en la integridad solo `mods/`, `resourcepacks/` y rutas protegidas | Verificado |
| 3 | **Los ajustes vuelven atrás** (idioma, RAM, Discord…) | `LauncherContext.tsx:751` (`...state.userSettings`), listeners en `:513-646` | Cambias ajustes → Jugar con token de Microsoft caducado → se guarda la copia del arranque. Con `SIGNED_OUT` queda una cuenta con tokens vacíos | Partir de `launcherService.getUserSettings()` o de un ref | Verificado |
| 4 | **El tiempo de juego se cuenta dos veces** tras un lanzamiento fallido | `LauncherContext.tsx:1354-1357` | Jugar → `MODPACK_OUTDATED` → actualizar → jugar: listeners duplicados, `addPlaytime` doble, bandeja doble | En el `catch`, quitar también `unlistenStart`/`unlistenExit` | Verificado |
| 5 | **El auto-update de las betas está roto** en Windows y Linux | `scripts/generate-prerelease-manifest.cjs:43-46,148` | Pasar de `beta.1` a `beta.2`: URL a un `.msi`/`.AppImage.tar.gz` que no existe o firma vacía | Copiar `url` y `signature` del `latest.json` de tauri-action; abortar si falta la firma | |
| 6 | **Rutas sin validar en paquetes y comandos** (seguridad) | `modrinth/downloader.rs:85`, `curseforge/manifest.rs:63`, `main.rs` (`run_install:555`, `delete_instance:921`, `remove_modpack:1286`, `save_modpack_image:476`, `add_mods_to_instance:1552`), `validate_modpack_id` acepta `:` | Un `.mrpack` con `path: "../../…/Startup/x.exe"` escribe fuera de la instancia; un id `../..` borra carpetas de fuera | Rechazar rutas absolutas, `..`, `:` y prefijos; `validate_modpack_id` en todos los comandos | |
| 7 | **El refresco automático del token de Microsoft no funciona** con los tokens en el llavero | `LauncherContext.tsx:513-560` | Siempre arranca con `refreshToken: ''`; solo se renueva al Jugar (y entonces salta el 3) | Añadir el `refreshToken` a las dependencias del efecto | |

## 🟠 Importante

| # | Fallo | Dónde | Arreglo |
|---|---|---|---|
| 8 | **Cambiar la carpeta de datos mezcla datos viejos y nuevos** (el mundo retrocede, mods duplicados) y lo jugado antes de reiniciar se pierde | `paths.rs:94-130`, `DataLocationSettings.tsx:37`, `main.rs:1095` | Copiar a una carpeta vacía, reiniciar al momento y bloquear mientras haya juego, descargas de Java o copias. Si la carpeta guardada no existe (USB), volver a la de por defecto y avisar (`paths.rs:29-45`) |
| 9 | **`known-errors.json` remoto sin validar**: una entrada mal formada rompe los diálogos de error de todos los launchers instalados | `utils/knownErrors.ts:231,234-235,299-300` | Validar cada entrada, `try/catch` en el matcher, `schemaVersion`, ids locales `crash_`/`preflight_` primero |
| 10 | **El canal estable depende de que el bot haga push de `latest.json` a `main`** después de publicar | `tauri.conf.json:79`, `build-and-release.yml:178-257` | Usar `releases/latest/download/latest.json`; generar el manifiesto antes de publicar. Revisar si funcionó con la beta.1 |
| 11 | **Cancelar no es atómico**: una 2.ª instalación borra el abort de la 1.ª, la extracción sigue escribiendo mientras se borra la carpeta y una actualización cancelada deja mods de dos versiones (luego "integridad" a un jugador honrado) | `launcher.rs:95-117,575,636`, `curseforge/processor.rs:71,105-166`, `extraction.rs:59` | Tomar el lock antes del `spawn`, token de cancelación en la extracción, esperar antes de borrar, marcar "actualización incompleta" |
| 12 | **El auto-update puede cerrar el launcher con un juego abierto**, una importación o un cambio de versión | `LauncherContext.tsx:915` | Incluir `playingCountRef` e importaciones/cambios de versión/borrados en el chequeo |
| 13 | **Cambiar de versión jugando o en paralelo** rompe la instancia o marca en error a otra | `VersionsSection.tsx:109`, `LauncherContext.tsx:845-903` | Pasar por `performModpackAction`; tratar `INSTALL_CANCELLED` |
| 14 | **Importar el mismo ZIP dos veces** hace desaparecer la 1.ª importación | `LauncherContext.tsx:1975-1987`, `MyModpacksPage.tsx:636-672` | No resetear con `INSTALL_IN_PROGRESS`; bloquear el botón |
| 15 | **El diagnóstico de crash da causas falsas** (lee un `latest.log` viejo; el stderr de la JVM no se captura) | `minecraft.rs:1031-1035` | Ignorar `latest.log` anterior a `launched_at`; capturar stderr |
| 16 | **Detener durante la verificación no detiene**: el juego se abre sin control | `minecraft.rs:89-93,930-932`, `main.rs:1343-1356` | En `LAUNCHING`, marcar la cancelación y mirarla antes de `launch()` |
| 17 | **La ventana se queda escondida** si el juego muere en menos de un segundo | `tray.rs:58,68-76` | No esconder si el id ya no está en `RUNNING_PIDS` |
| 18 | **Disco lleno se trata como error de red** y los reintentos pueden durar horas | `utils/downloader.rs:145,199`, `curseforge/downloader.rs:519-525`, `modrinth/downloader.rs:169-175` | Separar errores de disco y de red; quitar el bucle de 20 esperas |
| 19 | **Copias de mundos**: doble clic = dos copias al mismo `.part`; Cancelar no las para; con 3 reparaciones se pierde la única copia buena | `main.rs:560-563`, `world_backup.rs:18,130` | Copia dentro del lock; no rotar copias iguales o guardar siempre la más antigua |
| 20 | **La integridad se salta editando `instance.json`** (borrar `integrity` o cambiar `category`) | `main.rs:760,815,875-905`, `launcher.rs:603,742,764` | Packs official/partner sin integridad → pedir Reparar; firmar también `category` y los permisos. Decir que no es un anti-cheat |
| 21 | **Login OAuth frágil**: `www.luminakraft.com` falla por CORS; sin nonce | `oauth.rs:31,41,108` | Devolver el Origin validado; nonce de un solo uso; probar en Chrome/Edge |
| 22 | **Discord vuelve a "En el menú" después de apagarlo**, y pierde "Jugando" si Discord se abre tarde | `LauncherContext.tsx:1253,1296`, `discord_presence.rs:56-60` | Leer el ajuste actual en el listener; reenviar la última presencia al conectar |
| 23 | **Dos guardados a la vez en el llavero** pueden romper los tokens | `secure_store.rs:55-63`, `launcherService.ts:244` | `Mutex` global en `set/get/delete` |

## 🟡 Menor

- ✅ `Range`: un 206 que no empieza donde debe se acepta como archivo completo (`utils/downloader.rs:113-133`).
- ✅ Si `hash_file` falla, el ZIP se instala sin comprobar su SHA256 (`launcher.rs:436-439`).
- ✅ `manual_mods.rs:117` copia siempre a `mods/`, aunque sea un resourcepack o un shader.
- ✅ `saves.before-restore-*` se acumulan sin límite (`world_backup.rs:172`).
- ✅ "Copiar log" recorta antes de censurar: un token cortado puede escaparse (`share_log.rs:405`).
- ✅ El diálogo de crash enseña la ruta con el usuario de Windows (`LauncherContext.tsx:1288-1289`).
- ✅ `launcher.log` crece sin límite durante la partida (`log_file.rs:29`).
- 🟨 Un hilo por línea de consola y líneas desordenadas (event-emitter, `minecraft.rs:136,430`). — un solo listener; el orden depende de la librería.
- ✅ Borrar un modpack usa el estado `installing` y enseña un Cancelar inútil (`LauncherContext.tsx:1708`).
- ✅ Las betas se comparan como texto: `beta.10` < `beta.9` (`updateService.ts:319`); la "beta sin `--prerelease`" de `release.js:239-241` nunca se instala sola (`updateService.ts:117,329`).
- ✅ Nadie escucha `update-waiting-for-idle` (`updateService.ts:37`).
- ✅ Listener de logs que puede quedarse vivo (`ModpackDetailsRefactored.tsx:109-138`).
- ✅ CSP sin `ipc: http://ipc.localhost` (`tauri.conf.json:27`).
- ✅ `generate-troubleshooting.yml` sin `permissions: contents: write`: falla siempre.
- ✅ `build-and-release.yml:43-58` borra y recrea el tag sin `target_commitish`.
- ✅ `Cargo.lock` no se actualiza con la versión (`release.js`).
- ✅ La descripción de la release no saca las novedades del CHANGELOG (`generate-release-description.cjs`).

## Lo que los revisores vieron bien

`preflight.rs`, la conservación de la RAM, el cálculo de disco, la protección zip slip de
`extract_zip` y de restaurar copias, Java Temurin (SHA-256, hosts permitidos, límite de
tamaño), perfiles JVM, hilo de Discord, servidor OAuth (10 min), `log_batch`, la censura
de logs (JWT, Bearer, rutas `C:\Users` y OneDrive), el troceado del llavero, la migración
de ajustes, `progressThrottle`, `periodicRefresh`, `ram`, `jvmProfile`, `worldBackups` y
que el asistente no vuelve a salir a usuarios existentes.

## Orden recomendado

1. **Beta 2 cuanto antes**: 1, 2, 3, 4 y 5 (los dos primeros pueden quitar mods o impedir
   jugar a los testers; el 5 hace falta para que la beta 2 llegue sola).
2. **0.1.12**: 6, 7, 9, 10, 11, 12 y 13.
3. Después: el resto, empezando por 8 si alguien usa la opción de mover la carpeta.
