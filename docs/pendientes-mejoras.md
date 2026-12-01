# Mejoras pendientes (para más adelante)

Apuntado el 2026-11-29. **No empezar hasta que el dueño lo pida y dé el OK al plan.**

Contexto: el servidor acepta jugadores **premium y no premium**, así que el login de Microsoft no debe ser obligatorio (por eso 🟠-5 del informe se descartó).

## Reglas para cuando se haga

- Haz solo un plan de lectura. No toques `src/` hasta que yo diga OK.
- Usa `rg` y lecturas por rango. Cita `path:line`. No escanees todo el repo.
- Cambios mínimos. No hagas refactors que no pedí.
- No hagas `git push`. Pregunta antes de `git commit`.
- Si algo no está comprobado, escribe "unverified" y el comando para comprobarlo.
- Antes de empezar, dame el coste estimado en una línea.

## Mejoras

1. **Comprobación previa a instalar:** disco libre, RAM, Java, red y sesión Microsoft. Si falla algo, muestra un mensaje traducido con la solución.
2. **Descargas robustas:** reanudar con `Range`, reintentar cada archivo con espera creciente y un espejo de CDN de reserva.
3. **Cancelar instalación:** token de cancelación, comando `cancel_install` y botón Cancelar. Que no haga falta matar el proceso.
4. **Diálogo de crash:** si el juego sale con código distinto de 0, o dura menos de 60 s, explica la causa. Usa `latest.log` y el último crash report.
5. **Plugin de servidor que verifica los mods:** solo entra el jugador que tiene exactamente los mods del modpack. El launcher envía la lista con hashes. El servidor la compara con la oficial. Esto sustituye al anti-trampas del cliente, porque la clave HMAC es pública. Dime si el plugin va en un repo aparte y para qué servidor (Paper, Forge o Fabric).
6. **RAM automática** según el equipo del jugador. Mínimo 2 GB. Avisa si cambias su elección.
7. **Ocultar funciones de creador** (publicar, importar ZIP) si `userPermissions.canManage` es falso.
8. **Guardar los tokens de Microsoft en el llavero del sistema** (crate `keyring`) en vez de `localStorage`.
9. **Permitir elegir la carpeta de datos.** Evita fallos con tildes o ñ en la ruta.

## Entrega

Primero el plan: orden, archivos afectados y riesgos por mejora. Espera mi OK.
Al terminar cada mejora, informa así: **Hecho** (path:line + build/test), **Decisiones**, **Comprobación** (<5 min).

## Lo que ya existe de esta lista (hecho el 2026-11-29, revisar antes de planificar)

- **3. Cancelar:** ya hecho. `launcher::install_modpack_cancellable` + comando `cancel_install` + botón Cancelar en `ModpackActions.tsx`. Aborta la tarea de Tokio (no hace falta token). Probado con `cargo test e2e_cancel -- --ignored`.
- **4. Crash:** hecho en parte. El evento `minecraft-exited` ya envía `crashed`, `exitCode` y la ruta del último `crash-reports/*.txt`, y se muestra el diálogo "El juego se ha cerrado". Falta: la regla de "menos de 60 s" y leer/analizar `latest.log`.
- **2. Descargas:** hecho en parte. Ya hay `.part`, tiempo de espera por inactividad, reintentos por archivo y detección real de errores de red (`src-tauri/src/utils/net.rs`). Falta: reanudar con `Range`, espera creciente y espejo de CDN.
- **6, 7, 8 y 9:** hechas el 2026-11-29 (ver `docs/estado-sesion.md`).
- **1, 2 y 4:** hechas el 2026-11-29. La RAM se avisa al lanzar (mejora 6) y la sesión de Microsoft caducada ya se avisaba al pulsar Jugar.
- **5:** cambiada a "sin mod ni plugin, Forge 1.20.1". Análisis y opciones en `docs/mejora-5-verificar-mods.md`; espera tu decisión. Solo existe el aviso traducido de sesión de Microsoft caducada al pulsar Jugar.

## Hecho pero sin probar (2026-11-29)

Las dos están en el código. Esperan algo de fuera para poder probarlas.

- **Esconder en la bandeja al jugar** (`src-tauri/src/tray.rs`, ajuste `hideToTrayOnLaunch`, apagado por defecto). Falta: probar que la ventana vuelve sola al cerrar Minecraft. Se puede probar en local con un `.mrpack` y modo sin conexión (no necesita la key de producción).
- **Discord Rich Presence** (`src-tauri/src/discord_presence.rs`, ajuste `discordRichPresence`, encendido por defecto). Falta: crear una aplicación en el Developer Portal de Discord llamada "LuminaKraft" y pegar su Application ID en `DISCORD_APP_ID`. Hasta entonces no hace nada.

## Mejoras 1-13 de 2026-11-30 (rama `chore/mejoras-1-13`)

**Hecho (bloque A, 4 commits):** 4 (validar id en `read_instance_log` y `get_instance_file_paths`), 3 (animaciones y límites de descarga al backend), 2 (plurales `_one`/`_other`) y 13 (clippy: de 47 a 2 errores; los 2 que quedan están en `integrity.rs`, falta tu OK para tocarlo).

**Hecho (bloque B, 3 commits en `chore/mejoras-bloque-b` del clon oficial):** 1 (compartir y copiar el `launcher.log` censurado desde Ajustes → Soporte), 7 (progreso limitado a 250 ms) y 6 (evento `minecraft-log-batch-<id>`; se quitó el evento por línea). Sin probar con el juego abierto.

**Hecho (bloque C, 3 commits en `chore/mejoras-bloque-c`):** 5 (la RAM personalizada o global se conserva al actualizar o reparar; el caso vacío usa `recommended` también en Rust), 10 (botón "Volver a Desactivado", solo para ese modpack) y 9 (Temurin por modpack: campo `javaDistribution` y comando `update_instance_java_settings`). Sin probar con un modpack real.

**Hecho (bloque D, 4 commits en `chore/mejoras-bloque-d`):** 12 (`tauri-build.js` sin `npx` y paquetes npm de Tauri fijados a las versiones de Rust; `npm run tauri:build` genera el instalador y solo falla al firmar sin `TAURI_SIGNING_PRIVATE_KEY`), 8 (copias de `saves/` antes de actualizar o reinstalar, activado por defecto, 3 últimas, restaurar desde las opciones del modpack) y 11 (opción A documentada en `mejora-5-verificar-mods.md`, sin código). Sin probar con un modpack real.

**Pendiente (revisado el 2026-12-01):**
- ~~Los 2 errores de clippy en `integrity.rs`~~: hecho (`&PathBuf` → `&Path`). `cargo clippy -- -D warnings` ya pasa. Los 2 avisos antiguos de `--all-targets` en código de tests (`integrity.rs`, `log_batch.rs`) también están arreglados: `cargo clippy --all-targets -- -D warnings` pasa.
- Probar todo con un modpack que se pueda instalar en la base local. Con el proxy local de CurseForge (commit `896a9cc` de `main`) también sirven los de CurseForge, pero hace falta tu propia key en `supabase/functions/.env` del backend y `supabase functions serve`. Sin key: usar un `.mrpack`.
- Nada está subido: las ramas están apiladas (`trabajo-local` → `chore/mejoras-bloque-b` → `-c` → `-d`). `main` ya está mezclado en `-d`.

## Estado real a 2026-12-01

Varias cosas que este documento daba por pendientes ya están en el código:

- **Descargas (2):** reanudar con `Range`, espera creciente (2 s, 4 s, 8 s…) y espejos de reserva en `src-tauri/src/utils/downloader.rs` (`mirrors_for`, `backoff`), con tests.
- **Crash (4):** regla de "menos de 60 s" (`SHORT_SESSION_SECS`) y análisis de `latest.log` y del crash report en `src-tauri/src/minecraft.rs` (`diagnose_crash`).
- **Diseño `docs/design/java-jvm-logs-perf.md`:** implementado (Temurin, perfiles de JVM, log censurado, menos CPU), aunque su cabecera aún dice "sin implementar".

Lo único que falta de verdad:

- ~~Probar con un modpack real~~ y ~~bandeja al jugar~~: hecho el 2026-12-01, ver "Pruebas con el juego abierto". Solo queda sin probar **actualizar** un modpack a una versión nueva.
- **Discord Rich Presence:** crear la app en el Developer Portal y pegar el Application ID en `DISCORD_APP_ID` (`src-tauri/src/discord_presence.rs:14`).
- **Diseño visual (`docs/design/diseno-visual.md`):** fases 0 a 5 hechas (2026-12-01; L-01, L-03, L-04, L-08 y L-09 aprobados). Queda lo marcado como versión 2 (formularios de publicar, asistente, ventana de opciones, colores de marcas, nombres técnicos de Ajustes, mayúsculas). Comprobado el 2026-12-01 en el navegador contra la Supabase local: Inicio, Explorar (tarjeta con ratón y teclado), Detalle (pestañas, versiones con "v", sin insignias vacías), Mis Modpacks, Cuenta, Ajustes y Acerca de (versión 0.1.10). La app de escritorio compila y arranca sin errores, pero no se ha manejado su ventana (no había control del escritorio en la sesión). Importar un ZIP roto en la app de escritorio: comprobado por el dueño el 2026-12-01, sale la ventana "ZIP dañado" con el error original en los detalles.

## Pruebas con el juego abierto (2026-12-01)

En la app de escritorio (versión dev contra la Supabase local, y versión release para el log), con dos modpacks de Modrinth para Fabric 1.20.1: Fabulously Optimized 5.4.1 (instancia `Fabulously_Optimized`) y Cobblemon 1.5.2 (para cancelar).

**Funciona:**
- Bandeja al jugar: el launcher se esconde al abrir el juego y vuelve al cerrarlo.
- Diálogo de crash.
- Copias de `saves/`: se crean al reinstalar y se pueden restaurar.
- La RAM personalizada se conserva tras Reparar.
- Temurin por modpack y perfil de JVM "Equilibrado".
- Cancelar una instalación.
- Log censurado: oculta `C:\Users\<usuario>` (probado con la versión release).
- Arreglo `3391d03`: al abrir un modpack importado no sale ningún "Error fetching modpack from Supabase" y no se hace ninguna petición a Supabase.
- Arreglo `2b041ef`: al cancelar la importación de Cobblemon (al 75 %) se borra `instances/Cobblemon_Modpack_Fabric_` y el modpack desaparece de "Mis Modpacks".

**Detalles menores vistos (arreglados y comprobados en la app el 2026-12-01):**
- Si cancelas estando en la página del modpack, esta se quedaba en "Importando modpack… Por favor espera" con un botón "Instalar". Ahora vuelve sola a la lista.
- Cancelar salía dos veces en la consola como error ("Error installing modpack from ZIP: … INSTALL_CANCELLED"). Ahora solo sale "[Import] Import cancelled by the player".

**Sin explicar:** la versión dev se cerró sola una vez con la bandeja activada y no se repitió en 20 pruebas. Desde `7f674b4`, `launcher.log` apunta con hora por qué se cierra el launcher; si vuelve a pasar en la versión release, mirar ahí.

**Truco para probar:** arrancar la app con `$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'` permite leer su consola y pulsar botones desde fuera (protocolo de depuración de Chrome en `127.0.0.1:9222`). La ventana de elegir archivo es la de Windows y hay que manejarla a mano: Tauri no deja sustituir `__TAURI_INTERNALS__.invoke`.

## Sin la key de Supabase de producción (decidido el 2026-12-01)

El compañero que lleva Supabase **no va a pasar** la key de producción (`.env.local`). Todo se prueba contra la Supabase local del repo Backend (`supabase start`).

**Se puede hacer sin la key:**
- Instalar, actualizar, reparar y lanzar modpacks `.mrpack` de Modrinth en modo sin conexión (el juego no llama a Supabase). Probado con el juego abierto el 2026-12-01 (salvo actualizar).
- Modpacks de CurseForge en local, si creas tu propia key de CurseForge (gratis) en `supabase/functions/.env` del backend y arrancas `supabase functions serve`.
- Iniciar sesión con Microsoft para jugar (va directo a Microsoft, no a Supabase). Sin probar en local.
- Copias de `saves/`, RAM, Temurin, perfiles de JVM, diálogo de crash, bandeja al jugar y log censurado: todo probado el 2026-12-01.
- Discord Rich Presence (solo necesita el Application ID de Discord, no Supabase).
- Todo el diseño visual, los tests de JS y Rust y el instalador sin firmar.
- El catálogo de prueba de la Supabase local (los modpacks del `seed.sql`, que tienen la URL falsa).

**No se puede hacer sin la key (o sin acceso a producción):**
- Iniciar sesión con la cuenta LuminaKraft: el login pasa por luminakraft.com, que es producción.
- Por tanto, tampoco: vincular Discord, sincronizar roles (`sync-discord-roles`), ver el apartado de publicar como admin/partner con una cuenta real, publicar o editar modpacks reales, borrar la cuenta (`delete-account`).
- Ver el catálogo real de modpacks publicados ni sus estadísticas y reseñas.
- Usar el proxy de CurseForge de producción.

Lo que necesite producción se le pide al compañero que lo pruebe él, o se prueba después de publicar una versión.

