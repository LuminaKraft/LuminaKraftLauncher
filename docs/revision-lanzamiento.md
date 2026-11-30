# Revisión antes del lanzamiento: LuminaKraft Launcher

**Fecha:** 2026-11-29
**Alcance:** revisión solo de lectura del código del launcher (Rust + React). La carpeta `supabase/` (migraciones SQL, políticas RLS y edge functions) **no está en el repositorio**, así que todo lo que depende del servidor aparece como *sospecha*.
**Objetivo:** que un jugador normal instale el modpack del servidor y entre a jugar a la primera.

## Estado de los revisores

| Revisor | Foco | Estado |
| --- | --- | --- |
| `egm-codebase-details` | Errores reales en instalar, actualizar y lanzar | completado |
| `egm-design` | Robustez: red, antivirus, Java, disco, integridad, auto-update | completado |
| `egm-implementation-readiness` | Mensajes, i18n, login, seguridad, logs | completado |
| `egm-zoom-out` | Funciones que sobran o complican | completado |
| `egm-inventive-catalyst` | Mejoras de alto impacto para el jugador | completado |

He quitado los duplicados: cuando varios revisores encontraron lo mismo, aparece una sola vez. Una contradicción entre revisores quedó resuelta leyendo el código: si falla la consulta del límite de descargas, la instalación **sí continúa** (`src/contexts/LauncherContext.tsx:902-905`), así que eso no se incluye como hallazgo.

**Leyenda:** **[C]** = confirmado leyendo el código · **[S]** = sospecha (depende de algo externo: servidor, crate `lyceris`, versión de Windows o red).

## Resumen

| Prioridad | Nº |
| --- | --- |
| 🔴 Bloqueante | 8 |
| 🟠 Importante | 22 |
| 🟡 Mejora | 24 |
| **Total** | **54** |

---

## 🔴 Bloqueantes antes de abrir el servidor

### 🔴-1. Si la sesión de Microsoft caduca, el juego se lanza en modo offline sin avisar [C]
- **Qué pasa:**
  - El token de Minecraft caduca unas 24 h después del login.
  - Si al pulsar Jugar falla la renovación (refresh token caducado o revocado, cambio de contraseña, un corte de red momentáneo), el código lanza el juego en modo **offline** con el nombre guardado en la configuración. Solo deja un `println!`.
  - Si el servidor está en *online-mode*, expulsa al jugador con "Failed to verify username / Invalid session". El jugador cree que el servidor está roto.
  - La renovación al arrancar el launcher tampoco avisa: solo escribe en consola.
- **Dónde:**
  - `src-tauri/src/minecraft.rs:265-272` (falla la renovación) y `src-tauri/src/minecraft.rs:284-290` (no hay cuenta guardada).
  - `src/contexts/LauncherContext.tsx:489-491` (renovación al arrancar).
  - El aviso de "token caducado" solo se ve si el jugador abre Ajustes: `src/components/Settings/MicrosoftAuth.tsx:142`.
- **Cómo arreglarlo:**
  - Si el método de autenticación es `microsoft` y la renovación falla, devolver un error con código (por ejemplo `AUTH_REFRESH_FAILED`) en vez de caer a offline.
  - En el frontend, mostrar un diálogo traducido: "Tu sesión de Microsoft ha caducado: inicia sesión de nuevo", con botón de login.
  - Usar offline solo si el jugador lo eligió expresamente.
- **Tamaño:** pequeño.
- **Revisores:** los 4 que analizaron el flujo coinciden.

### 🔴-2. Si falla un lote de la API de CurseForge, desaparecen hasta 50 mods sin aviso (y puede borrar los que ya había) [C]
- **Qué pasa:**
  - `fetch_mod_files_batch` pide la información de los mods en lotes de 50. Si un lote falla (5xx, 429 tras los reintentos, JSON inválido), lo registra en el log y **sigue con datos parciales**.
  - Esos mods no se descargan, no salen en `failed_mods` (no aparece ningún diálogo) y quedan fuera de `expected_filenames`.
  - En una actualización, o en un pack sin datos de integridad, la limpieza borra del disco los mods "no esperados", incluidos los que el jugador ya tenía bien instalados.
  - El día de apertura, con muchos jugadores instalando a la vez a través del único proxy `curseforge-proxy`, que comparte una sola API key, un 429 es muy probable.
  - Resultado: "instalación completada", pero el juego crashea o el servidor rechaza al jugador por mods que no coinciden.
- **Dónde:**
  - `src-tauri/src/modpack/curseforge/downloader.rs:134-137`, `:164-179`, `:510-513`.
  - Limpieza: `src-tauri/src/modpack/curseforge/processor.rs:333-387`.
- **Cómo arreglarlo:**
  - Si falla cualquier lote, reintentar ese lote y, si sigue fallando, devolver error.
  - No pasar nunca una lista incompleta a las funciones de limpieza.
- **Tamaño:** pequeño.

### 🔴-3. La instalación puede quedarse colgada para siempre y no hay botón de cancelar [C]
- **Qué pasa:**
  - **Bucles sin límite por hash incorrecto:** si el hash de un mod de CurseForge no coincide, se vuelve a descargar indefinidamente.
    - `verify_file_hash` devuelve `false` si el archivo no existe (el antivirus lo ha puesto en cuarentena) o si la API no trae SHA1.
    - En los dos casos el bucle no termina nunca.
  - **Bucles sin límite por red:** los errores de red se reintentan cada 5 s sin tope:
    - el ZIP del modpack,
    - la información de los mods,
    - cada mod de CurseForge,
    - cada archivo de Modrinth.
  - **Escenario:** el jugador está en una red (instituto, ISP, antivirus con escudo web) que bloquea `edge.forgecdn.net` o R2. Ve "Esperando red…" o la barra parada en el 75 % para siempre, y solo puede salir matando el proceso.
  - **No existe ningún comando de cancelación** (está la lista de comandos en `src-tauri/src/main.rs:1555-1602`).
- **Dónde:**
  - Bucle por hash: `src-tauri/src/modpack/curseforge/downloader.rs:387-403` y `:183-196`.
  - Bucles por red:
    - `src-tauri/src/launcher.rs:331-337` (ZIP del modpack)
    - `src-tauri/src/modpack/curseforge/downloader.rs:250-271`, `:408-413`, `:481-502`
    - `src-tauri/src/modpack/modrinth/downloader.rs:169-175`
- **Cómo arreglarlo:**
  - Copiar el límite que ya existe en Modrinth (`MAX_HASH_RETRIES = 5`, `modrinth/downloader.rs:133-163`).
  - Si no hay SHA1, aceptar el archivo cuando el tamaño coincide.
  - Poner un tope de unos 2-10 min a la espera de red y, al llegar, dar un error que diga qué servidor no responde.
  - Añadir un token de cancelación por instalación, un comando `cancel_install` y un botón Cancelar.
- **Tamaño:** mediano.

### 🔴-4. Los tiempos límite cuentan la descarga completa: con conexiones lentas la instalación falla siempre [C en el código; el efecto real depende del ancho de banda]
- **Qué pasa:**
  - **Minecraft y Java:** el cliente tiene `timeout(30s)`, y en reqwest ese límite cubre también la lectura del cuerpo.
    - Se descargan 10 archivos a la vez en 4 categorías en paralelo, así que el `client.jar` (~25 MB) o los módulos de Java pueden no terminar en 30 s con ~10 Mbps compartidos.
    - No hay reintento por archivo: un fallo tumba toda la instalación, y volver a pulsar repite el mismo fallo.
  - **ZIP del modpack:** el límite es de 300 s en total. Un ZIP de 400 MB a 1 MB/s no termina nunca.
    - Cada intento empieza desde 0 (no se reanuda).
    - "Failed to read chunk" no coincide con los textos que se usan para detectar errores de red, así que cuenta como fallo definitivo.
  - **[S]** El cliente de mods de CurseForge también tiene `timeout(30s)` (`curseforge/downloader.rs:17`).
- **Dónde:**
  - `src-tauri/src/parallel_download.rs:282-284`; falta de reintento en `:423-426` y `:469-480`.
  - `src-tauri/src/utils/downloader.rs:17`, `:52`, `:57`.
- **Cómo arreglarlo:**
  - Cambiar el límite total por `connect_timeout` más `read_timeout` (tiempo máximo sin recibir datos).
  - Reintentar cada archivo 3-5 veces con espera creciente.
  - Reanudar el ZIP con la cabecera HTTP `Range` (R2 la soporta).
- **Tamaño:** mediano.

### 🔴-5. Las descargas cortadas dejan un `.jar` a medias en `mods/` y la instalación "termina bien" [C]
- **Qué pasa:**
  - El archivo se escribe directamente en su ruta final.
  - Si la conexión se corta a mitad, se sale con `?` sin borrar el archivo parcial.
  - Si el tamaño no coincide con `Content-Length`, solo se escribe un aviso.
  - El mod se apunta como fallido, con "Mod ID: undefined" porque no se guarda el `projectId`, pero la instancia queda como `installed`.
  - Si el jugador cierra el diálogo y pulsa Jugar, Forge o Fabric crashea con un error de ZIP corrupto ("END header").
- **Dónde:**
  - `src-tauri/src/utils/downloader.rs:52-61` y `:76-78`.
  - `src-tauri/src/modpack/curseforge/downloader.rs:405-428`; falta `projectId` en `:418-423`.
- **Cómo arreglarlo:**
  - Descargar a `*.part` y renombrar solo después de comprobar tamaño y hash.
  - Tratar un `Content-Length` distinto como error.
  - Borrar el archivo ante cualquier fallo.
- **Tamaño:** pequeño.

### 🔴-6. Los mods que no se pueden descargar no tienen forma de recuperarse [C]
- **Qué pasa:**
  - Hay mods de CurseForge cuyo autor desactivó la distribución por terceros (`downloadUrl` nulo). Al jugador se le manda a descargarlos a mano, pero:
    - El diálogo de mods fallidos se abre **sin `instancePath`**, así que el botón "Instalar y cerrar" no aparece nunca. Solo existe "Saltar".
    - Aunque se pasara la ruta, el código parte la ruta por `/`, lo que falla con las rutas de Windows (usan `\`).
    - Además copiaría a `<instancia>/.minecraft/mods`, cuando el juego usa `<instancia>/mods`.
    - Con `allow_custom_mods=false`, un jar añadido a mano se marca como "Archivo no autorizado" y bloquea el lanzamiento. "Reparar" reinstala, borra el jar y vuelve a fallar al descargarlo.
  - La instancia queda marcada como instalada aunque falten mods, así que el servidor rechaza al jugador.
- **Dónde:**
  - `src/contexts/LauncherContext.tsx:1786-1790`.
  - `src/components/FailedModsDialog.tsx:206`, `:388`, `:407` (ruta relativa al componente).
  - `src-tauri/src/filesystem.rs:567-568`.
  - `src-tauri/src/modpack/integrity.rs:209-216` y `:291-315`.
  - `src-tauri/src/modpack/curseforge/downloader.rs:330-375`.
- **Cómo arreglarlo:**
  - **Para el lanzamiento (sin tocar código):** asegurarse de que el modpack del servidor produce **cero** mods fallidos, metiendo esos jars en `overrides/mods/` o usando versiones de Modrinth. Probarlo con una instalación limpia.
  - **En el código:**
    - Pasar `modpackId` al diálogo y copiar a `instance_dir/mods`.
    - Guardar en los datos de integridad el hash esperado de los archivos fallidos y aceptarlo al verificar.
    - Bloquear Jugar en packs oficiales mientras falten mods obligatorios.
- **Tamaño:** pequeño (contenido) / mediano (código).

### 🔴-7. Cuando publicas una actualización del modpack, los jugadores siguen pulsando "Jugar" con la versión vieja [C]
- **Qué pasa:**
  - Con una versión desactualizada, el botón principal sigue siendo Jugar; Actualizar es solo un botón secundario.
  - **Si `allow_custom_mods=true`:** el jugador entra con mods viejos y el servidor lo expulsa por mods que no coinciden.
  - **Si `allow_custom_mods=false`:** la comprobación SHA256 contra el servidor falla.
    - Aparece un modal de "integridad / anti-trampas" con un mensaje fijo en español ("Versión del modpack no coincide…") que sugiere que el jugador ha manipulado archivos.
    - Afecta a **todos** los jugadores en cuanto publicas cualquier hotfix.
- **Dónde:**
  - `src/components/Modpacks/.../ModpackActions.tsx:186-194` y `:374-381`; mismo patrón en `ModpackCard.tsx`.
  - `src/services/launcherService.ts:891-915`.
  - `src-tauri/src/main.rs:647-656` y `:695`.
  - `src/contexts/LauncherContext.tsx:1820-1826`.
- **Cómo arreglarlo:**
  - Para el modpack del servidor, tratar toda actualización como obligatoria: actualizar automáticamente antes de lanzar, o sustituir Jugar por "Actualización necesaria".
  - Dar al desajuste de versión su propio mensaje traducido, separado del anti-trampas.
- **Tamaño:** pequeño-mediano.

### 🔴-8. Seguridad: el cliente escribe columnas de privilegios y verificación en `users` [C en el cliente; S en RLS, que no está en el repo]
- **Qué pasa:**
  - Desde el frontend se escriben, con un `.update()` normal sobre la fila del propio usuario:
    - `is_minecraft_verified`, `microsoft_id`, `minecraft_uuid`
    - `is_discord_member`, `has_partner_role`, `partner_id`, `discord_roles`
  - Para que eso funcione, la RLS tiene que permitir UPDATE sobre esas columnas.
  - Si la política es simplemente `auth.uid() = id`, cualquier usuario con la anon key pública (que va en el frontend) puede hacer desde la consola de desarrollo `has_partner_role=true` (y quizá `role='admin'`). También podría apropiarse del `minecraft_uuid` de otro jugador.
  - **[S]** `delete-account` y `sync-discord-roles` reciben `userId` en el cuerpo de la petición. Si la edge function confía en ese campo en lugar de en el `sub` del JWT, un usuario podría borrar o modificar la cuenta de otro.
- **Dónde:**
  - `src/services/authService.ts:446-452`, `:1146-1149`, `:923-929`, `:1339-1341`.
  - `src/services/supabaseClient.ts:100-105`.
- **Cómo arreglarlo:**
  - Revisar la RLS de `users` en Supabase **antes de abrir**.
  - Quitar el permiso UPDATE de esas columnas al rol `authenticated` (GRANT por columna o un trigger `BEFORE UPDATE` que lo rechace).
  - Mover la verificación de Minecraft y la desvinculación de Discord a edge functions.
  - Las edge functions deben usar siempre el `sub` del JWT.
  - Meter `supabase/` (migraciones y funciones) en el repositorio para poder auditarlo.
- **Tamaño:** mediano.

---

## 🟠 Importante

### 🟠-1. Los mensajes de error amigables y el diálogo de "errores conocidos" no salen nunca en las acciones normales [C]
- **Qué pasa:**
  - Instalar, actualizar, lanzar, reparar y reinstalar capturan cada uno su propio error. Por eso la traducción de errores (`1296-1435`) y `matchKnownError` nunca se ejecutan.
  - El jugador ve textos crudos como "Failed to install modpack: Failed to read chunk: error decoding response body", aunque ya existe una entrada `decoding_response` en la lista de errores conocidos.
  - La clasificación usa un texto pasado a minúsculas, y eso causa errores:
    - "no such file or directory" se presenta como "No se pudo extraer el ZIP".
    - La comprobación de `:1367` no puede coincidir nunca (busca texto con mayúsculas).
    - Cualquier texto que contenga "java" se presenta como "Java no válido".
- **Dónde:** `src/contexts/LauncherContext.tsx:978-1010`, `:1020-1023`, `:1131-1160`, `:1172-1174`, `:1197-1199`, `:1296-1435`.
- **Cómo arreglarlo:**
  - Crear un helper `presentActionError(action, err)` y llamarlo desde todos los `catch`.
  - Hacer que Rust devuelva códigos de error y mapearlos a claves i18n.
  - Ordenar las comprobaciones de la más específica a la más general.
- **Tamaño:** pequeño-mediano.

### 🟠-2. Muchos mensajes para el jugador están fijos en español (o en inglés) [C]
- **Dónde:**
  - `src/contexts/LauncherContext.tsx:1314`, `:1320`, `:1347`, `:1364-1408`, `:1174`, `:1199`.
  - `src/services/launcherService.ts:666`, `:669`, `:685`, `:689`, `:777`, `:832`, `:943`, `:1028`, `:1086`, `:1209`, `:1224`, `:1526`, `:1586`.
  - `src-tauri/src/main.rs:651`, `:1112`, `:1131`, `:1327-1329`.
  - `src-tauri/src/launcher.rs:301`, `:341`.
  - `src/components/Settings/DiscordAuth.tsx:67`.
  - `src/components/Account/AccountPage.tsx:291-351`.
- **Qué pasa:**
  - Un jugador que usa el launcher en inglés ve los errores en español.
  - `launcherService.ts:832` además sustituye el error real por "Error al instalar el modpack", con lo que se pierde la causa.
- **Cómo arreglarlo:** pasar todos estos textos a claves i18n en ambos idiomas y añadir a CI una comprobación de que las claves existen en todos los idiomas.
- **Tamaño:** pequeño.

### 🟠-3. Si Minecraft crashea al arrancar, el launcher no dice nada [C]
- **Qué pasa:**
  - El código de salida del juego se descarta (`let _ = guard.wait()`). El frontend vuelve a mostrar Jugar sin ninguna explicación (falta de RAM, mod roto, loader roto).
  - Los errores de instalación o verificación que se hacen justo antes de lanzar se ignoran ("Assuming offline and attempting to launch"), así que un fallo real del loader acaba en un crash críptico.
- **Dónde:**
  - `src-tauri/src/minecraft.rs:613`, `:619`, `:660`, `:666`, `:580-583`, `:627-630`.
  - `src/contexts/LauncherContext.tsx:1093-1123`.
- **Cómo arreglarlo:**
  - Enviar el código de salida en el evento `minecraft-exited`.
  - Si es distinto de 0, o la sesión duró menos de unos 60 s, abrir un diálogo "Minecraft se cerró inesperadamente" con:
    - el final de `latest.log` y el último `crash-reports/*.txt`, pasados por `matchKnownError`;
    - botones Reparar, Reinstalar y Exportar.
  - Antes de lanzar, ignorar solo los errores de red.
- **Tamaño:** mediano.

### 🟠-4. Los errores de login de Microsoft en el asistente inicial se ignoran sin avisar [C]
- **Qué pasa:**
  - Si el jugador cierra la ventana, deniega el acceso o su cuenta no tiene Minecraft (perfil de Game Pass sin crear), el spinner se para, no sale ningún mensaje y continúa en modo offline.
  - Después el servidor online-mode lo rechaza.
  - En Ajustes, en cambio, se muestra el error técnico sin traducir.
- **Dónde:**
  - `src/components/Onboarding/SetupWizard.tsx:61-62`.
  - `src/components/Settings/MicrosoftAuth.tsx:62`.
  - `src-tauri/src/main.rs:956`, `:1046`.
- **Cómo arreglarlo:** mapear los casos (cancelado, `access_denied`, sin licencia o perfil, tiempo agotado, red) a claves i18n y mostrarlos en el asistente.
- **Tamaño:** pequeño.

### 🟠-5. El asistente deja saltarse Microsoft y el modo por defecto es offline [C; solo importa si el servidor es online-mode]
- **Qué pasa:**
  - El paso de cuenta permite "configurar más tarde" y entonces se usa un nombre offline.
  - La tarjeta de Discord/LuminaKraft aparece al mismo nivel que Microsoft, como si fuera otra forma de iniciar sesión en Minecraft.
  - El jugador instala, lanza y el servidor lo expulsa.
- **Dónde:**
  - `src/components/Onboarding/SetupWizard.tsx:104-111`, `:209-259`.
  - `src/services/launcherService.ts:121`.
- **Cómo arreglarlo:** hacer obligatorio el login de Microsoft y pasar Discord a un paso opcional posterior.
- **Tamaño:** pequeño.

### 🟠-6. El botón "Ayuda / abrir ticket / Discord" de los modales de error no hace nada [C en la configuración]
- **Qué pasa:**
  - Estos modales usan `open()` de `@tauri-apps/plugin-shell`, pero `src-tauri/capabilities/default.json` no concede ningún permiso `shell:*`.
  - La única vía de soporte que tiene el jugador falla sin hacer nada.
  - Además, el botón "Unirse a Discord" del diálogo de límite de descargas solo escribe en el log.
- **Dónde:**
  - `src/components/UnknownErrorModal.tsx:87` y `src/components/KnownErrorModal.tsx`.
  - `src/contexts/LauncherContext.tsx:1807-1815`.
  - `src/components/RateLimitDialog.tsx:30` (usa `window.open`).
- **Cómo arreglarlo:** usar el comando `open_url`, que ya existe (se usa en `SetupWizard.tsx:121`), o añadir el permiso `shell:allow-open`.
- **Tamaño:** pequeño.

### 🟠-7. El launcher no guarda ningún log: no hay forma de ayudar a un jugador con problemas [C]
- **Qué pasa:**
  - La versión release no tiene consola (`windows_subsystem = "windows"`), todo se registra con `println!` y no hay ningún plugin de log.
  - La sección de logs oculta Copiar/Descargar cuando el log en memoria está vacío, así que después de reiniciar no se puede exportar el log del crash anterior.
  - Tampoco se puede acceder a `crash-reports/`.
- **Dónde:**
  - `src-tauri/src/main.rs:2` y `:1548-1554`.
  - `src/components/Modpacks/Details/Sections/LogsSection.tsx:160`.
- **Cómo arreglarlo:**
  - Añadir `tauri-plugin-log` con un archivo rotativo, que recoja tanto Rust como el webview.
  - Añadir en Ajustes "Abrir carpeta de logs" y "Exportar paquete de diagnóstico": log del launcher, `latest.log`, último crash report, SO, RAM, disco libre, versión, e `instance.json` sin tokens.
- **Tamaño:** mediano.

### 🟠-8. Doble clic en Instalar ejecuta dos instalaciones a la vez [C]
- **Qué pasa:**
  - El estado "ocupado" se activa después de esperar la consulta del límite de descargas, y el botón sigue habilitado mientras tanto.
  - Ambas instalaciones:
    - escriben en el mismo `temp/<id>.zip`;
    - borran la carpeta `temp_extract_*` de la otra;
    - escriben en el mismo `mods/`.
  - Resultado: ZIP corrupto, error "manifest.json no existe" o una instancia a medias.
- **Dónde:**
  - `src/contexts/LauncherContext.tsx:886`, `:914`.
  - `ModpackActions.tsx:165`, `ModpackCard.tsx:73-81`.
  - `src-tauri/src/launcher.rs:242`.
  - `curseforge/processor.rs:47-54`, `modrinth/processor.rs:46-53`.
- **Cómo arreglarlo:**
  - En Rust, un `Mutex<HashSet<modpack_id>>` que rechace una segunda instalación del mismo modpack.
  - En el frontend, un `Set` o `ref` síncrono que se compruebe antes del primer `await`.
- **Tamaño:** pequeño.

### 🟠-9. Lanzar dos veces seguidas puede abrir dos juegos [C]
- **Qué pasa:**
  - La comprobación de "ya en ejecución" se hace después de `install()`, que tarda varios segundos.
  - Dos clics abren dos clientes sobre la misma carpeta.
  - Cuando se cierra el primero, la interfaz marca como cerrado al segundo aunque siga abierto.
- **Dónde:** `src-tauri/src/minecraft.rs:586-603`, `:633-641`, `:615-618`.
- **Cómo arreglarlo:** reservar el ID antes de llamar a `install`.
- **Tamaño:** pequeño.

### 🟠-10. El botón Detener no consigue matar el juego [C el bloqueo; S que falle `wmic`]
- **Qué pasa:**
  - El vigilante de salida mantiene el lock del proceso durante toda la partida, y `stop_instance_process` espera a ese mismo lock: se bloquea.
  - La alternativa usa `wmic`:
    - **[S]** `wmic` viene desactivado en Windows 11 reciente.
    - Construye la ruta como `instances/<id>`, pero las carpetas se llaman con el nombre del modpack (`filesystem.rs:84-104`).
    - Solo busca `java.exe`, no `javaw.exe`.
  - La interfaz se queda en "deteniendo…" para siempre.
- **Dónde:** `src-tauri/src/minecraft.rs:21-62`, `:129`, `:611-614`.
- **Cómo arreglarlo:** guardar el PID al lanzar y matar con `taskkill /T /PID` sin tomar el lock.
- **Tamaño:** mediano.

### 🟠-11. La extracción del ZIP y la copia de overrides ignoran los errores [C]
- **Qué pasa:**
  - Los errores de `File::create`, `io::copy`, `create_dir_all` y `fs::copy` se descartan.
  - Si el disco se llena, el antivirus bloquea un archivo o hay un error de CRC, el archivo queda truncado o falta.
  - La instalación dice que ha ido bien y el juego crashea.
- **Dónde:**
  - `src-tauri/src/modpack/extraction.rs:76-78` (después solo comprueba que la carpeta no esté vacía: `:94-99`).
  - `src-tauri/src/modpack/curseforge/manifest.rs:110-112`.
- **Cómo arreglarlo:** recoger los errores (`try_for_each`) y hacer fallar la instalación.
- **Tamaño:** pequeño.

### 🟠-12. La detección de errores de red compara textos y probablemente no reconoce los errores reales de reqwest [S]
- **Qué pasa:**
  - Se buscan cadenas como "TIMEDOUT", "dns" o "Error de red". Con reqwest 0.12 el texto suele ser "error sending request for url…".
  - Consecuencias:
    - El bucle de 20 reintentos de la instalación de Minecraft probablemente nunca se activa.
    - Un corte a mitad de una descarga se trata como fallo definitivo.
- **Dónde:**
  - `src-tauri/src/launcher.rs:197-198`, `:331`.
  - `curseforge/downloader.rs:264-265`, `modrinth/downloader.rs:169-171`.
  - `parallel_download.rs:472`.
- **Cómo arreglarlo:** clasificar con `is_timeout()`, `is_connect()` e `is_body()` recorriendo la cadena de errores.
- **Tamaño:** mediano.

### 🟠-13. Tras fallar la primera instalación, el botón ofrece "Reparar", que no puede funcionar [C]
- **Qué pasa:**
  - `repair_minecraft` necesita `instance.json`, pero ese archivo solo se escribe al final de una instalación que termina bien.
  - El jugador pulsa Reparar y recibe "Instance not found", y además consume otro intento del límite de descargas.
- **Dónde:**
  - `src-tauri/src/main.rs:517-520`.
  - `src-tauri/src/launcher.rs:521`.
  - `ModpackActions.tsx:108-118`, `:247-254`; `ModpackCard.tsx:114-121`.
  - `src/contexts/LauncherContext.tsx:1003-1009`.
- **Cómo arreglarlo:** si no existen metadatos, mostrar "Reintentar instalación", o que la reparación haga una instalación completa.
- **Tamaño:** pequeño.

### 🟠-14. En packs no protegidos, cada actualización borra los mods y resource packs que añadió el jugador [C]
- **Qué pasa:**
  - Los datos de integridad solo se guardan para packs oficiales, de partner o protegidos.
  - Una instancia sin esos datos se trata como "legacy" y se aplica la limpieza agresiva **en cada actualización**: se borra cualquier `mods/*.jar` o `resourcepacks/*.zip` que no esté en el manifiesto.
  - El jugador pierde su minimapa o su pack de texturas.
- **Dónde:**
  - `src-tauri/src/launcher.rs:137-140` (`unwrap_or(true)`) y `:483`.
  - `curseforge/processor.rs:333-387`.
- **Cómo arreglarlo:** guardar siempre la lista de archivos (integridad v2), aunque el pack no esté protegido.
- **Tamaño:** pequeño.

### 🟠-15. Integridad: las rutas protegidas con subcarpetas siempre fallan en Windows [C; solo con `allow_custom_mods=false` y rutas protegidas]
- **Qué pasa:**
  - Al instalar, las claves se guardan con `/`. Al verificar se construyen con `relative.to_string_lossy()`, que en Windows usa `\`.
  - Por ejemplo, con `kubejs/server_scripts/x.js` cada lanzamiento da "Missing" + "Unauthorized" y se bloquea. Reinstalar no lo arregla.
- **Dónde:**
  - `src-tauri/src/modpack/integrity.rs:115`.
  - `curseforge/processor.rs:218`, `modrinth/processor.rs:211`.
- **Cómo arreglarlo:** añadir `.replace('\\', "/")`.
- **Tamaño:** pequeño. Si el servidor usa rutas protegidas, **súbelo a 🔴**.

### 🟠-16. Integridad: proteger carpetas en las que escribe el juego produce falsos positivos [C en la lógica]
- **Qué pasa:** si se protege `config`, los mods reescriben sus configs en la primera partida y el siguiente lanzamiento se bloquea como "archivo modificado". Reinstalar solo lo arregla hasta la siguiente partida.
- **Dónde:** `src-tauri/src/modpack/integrity.rs:273-283`; `src-tauri/src/main.rs:704`.
- **Cómo arreglarlo:** validar en el panel de administración que solo se protejan carpetas estáticas (`kubejs/`, `defaultconfigs/`), o hashear solo los archivos que vienen de overrides.
- **Tamaño:** pequeño.

### 🟠-17. Integridad: un archivo bloqueado por el antivirus se presenta como "posible manipulación" [C en el mapeo; S en el desencadenante]
- **Qué pasa:**
  - Cualquier error al hashear o recorrer carpetas se convierte en `InvalidSignature`: "Firma de integridad inválida (posible manipulación)".
  - Si Defender está escaneando un jar, al jugador se le acusa de hacer trampas.
- **Dónde:** `src-tauri/src/modpack/integrity.rs:264-269`.
- **Cómo arreglarlo:** crear un tipo `IoError` aparte, reintentar una vez y mostrar un mensaje neutro.
- **Tamaño:** pequeño.

### 🟠-18. Si no se puede borrar la carpeta temporal, falla toda la instalación al 97 % [C en la ruta; S en el desencadenante]
- **Qué pasa:**
  - Se usa `fs::remove_dir_all(&temp_dir)?`. Si el antivirus o el indexador tiene bloqueado un archivo, la instalación lanza error después de haber hecho todo el trabajo.
  - No se guarda `instance.json`, lo que también enlaza con 🟠-13.
- **Dónde:** `curseforge/processor.rs:191`; `modrinth/processor.rs:183`.
- **Cómo arreglarlo:** hacer la limpieza sin bloquear (`let _ =`). La siguiente ejecución ya barre las carpetas `temp_extract*` que queden.
- **Tamaño:** pequeño.

### 🟠-19. El auto-update del launcher cierra la app sin avisar, también en mitad de una instalación [C]
- **Qué pasa:**
  - Las actualizaciones estables se descargan en segundo plano y después se llama a `exit(0)` en Windows.
  - Si sacas un hotfix el día de apertura, a quien esté instalando se le cierra la ventana y se queda con una instancia a medias.
- **Dónde:** `src/App.tsx:88-93`; `src/services/updateService.ts:427-435`.
- **Cómo arreglarlo:** mostrar un modal bloqueante "Actualizando launcher…", o aplazar la actualización mientras haya alguna operación en curso.
- **Tamaño:** pequeño.

### 🟠-20. El manifiesto del auto-updater es frágil [C en el contenido; S en la ventana de fallo]
- **Qué pasa:**
  - **URLs que cambian:** `latest.json` apunta a `releases/latest/download/...`.
    - En macOS los nombres de archivo no llevan versión: entre la publicación y el commit del manifiesto, la URL sirve el binario nuevo con la firma vieja y la verificación de firma falla.
    - La URL de Windows lleva `0.1.10`, así que da 404 en cuanto exista otra versión.
  - **Manifiesto vacío:** si falla `wget`, CI publica `{"platforms":{}}`, y `check()` falla para todos hasta la siguiente versión.
  - **[S]** `updateRelease` no se espera con `await`, así que la release podría quedarse en borrador.
- **Dónde:**
  - `latest.json:8`, `:12`, `:16`, `:20`.
  - `src-tauri/tauri.conf.json:79`.
  - `.github/workflows/build-and-release.yml:153`, `:203-206`.
- **Cómo arreglarlo:**
  - Usar URLs con versión (`releases/download/vX.Y.Z/...`).
  - Hacer fallar el job en vez de publicar un manifiesto vacío.
  - Añadir `await` a la llamada.
  - Añadir un paso de CI que compruebe que los 4 archivos de versión coinciden con el tag.
  - Las versiones están sincronizadas ahora mismo (0.1.10).
- **Tamaño:** pequeño.

### 🟠-21. Seguridad: el callback local de OAuth no comprueba `state` [C en el código; S en que sea explotable]
- **Qué pasa:**
  - El servidor local acepta cualquier POST que traiga `access_token` y `refresh_token`, sin `state`, nonce ni comprobación de `Content-Type`.
  - Una web maliciosa podría enviar un POST `text/plain` con los tokens del atacante y dejar al jugador conectado en la cuenta del atacante. Después `syncMicrosoftData` escribiría en esa cuenta el UUID de Minecraft del jugador.
  - Lo mitigan el puerto aleatorio y la Private Network Access de Chrome.
- **Dónde:** `src-tauri/src/oauth.rs:47-68`; `src/services/authService.ts:446`.
- **Cómo arreglarlo:** generar un `state` aleatorio en Rust y exigirlo, exigir JSON y comprobar `Origin`.
- **Tamaño:** pequeño.

### 🟠-22. La CSP bloquea llamadas que el propio launcher necesita (Discord, Modrinth, GitHub) [C en la configuración; S en el impacto]
- **Qué pasa:**
  - `connect-src` solo permite Supabase, CDN, R2 y `file:`, pero el frontend hace `fetch` a `discord.com/api/users/@me`, `api.modrinth.com` y `api.github.com`.
  - Vincular Discord desde una cuenta Microsoft podría no guardar `discord_id`.
  - La comprobación de versiones prerelease falla.
- **Dónde:**
  - `src-tauri/tauri.conf.json:27`.
  - `src/services/authService.ts:672`, `:698-709`.
  - `src/services/modrinthService.ts:34`.
  - `src/services/updateService.ts:120`.
- **Cómo arreglarlo:** añadir esos dominios a `connect-src` o mover las llamadas a Rust, y probar a vincular Discord.
- **Tamaño:** pequeño.

---

## 🟡 Mejora

Fiabilidad y entorno:

1. **No se comprueba el espacio libre en disco, y el mensaje de "disco lleno" no sale nunca en Windows [C].**
   - No hay ninguna comprobación antes de descargar (encajaría en `src-tauri/src/launcher.rs:122`).
   - `src/contexts/LauncherContext.tsx:1373` busca el texto "no space left", pero Windows devuelve "os error 112".
   - **Arreglo:** comprobar el espacio con `sysinfo::Disks` (tamaño del ZIP × 2,5 + 1 GB) y mapear el error 112. **Tamaño:** pequeño.
2. **La RAM por defecto es fija (4096 MB) [C].**
   - En un portátil de 4 GB se queda todo el sistema sin memoria.
   - El ajuste de seguridad solo se aplica en el modo "recomendado" y cambia la elección del jugador sin avisar.
   - **Dónde:** `src/services/launcherService.ts:119`, `:856-876`.
   - **Arreglo:** usar por defecto la mitad de la RAM del equipo, con un mínimo de 2 GB. **Tamaño:** pequeño.
3. **El loader se marca como instalado solo por versión de Minecraft [S].**
   - Si otro pack usa la misma versión de MC con otro loader, o el loader falló una vez, se salta su instalación. En el lanzamiento se reintenta, pero ahí los errores se ignoran.
   - **Dónde:** `src-tauri/src/meta.rs:68-74`; `src-tauri/src/launcher.rs:176`; `src-tauri/src/minecraft.rs:339-364`.
   - **Arreglo:** marcar la instalación con MC + loader + versión del loader. **Tamaño:** pequeño.
4. **Los `.zip` de CurseForge siempre van a `resourcepacks/` [C].** Los shaders no aparecen en Iris/Oculus.
   - **Dónde:** `curseforge/downloader.rs:318-327`; `curseforge/processor.rs:122-126`.
   - **Arreglo:** elegir la carpeta según el `classId` (6552 shaders, 12 resource packs, 6945 datapacks). **Tamaño:** mediano.
5. **Cada actualización sobrescribe el `options.txt` del jugador [C],** si el pack lo incluye.
   - **Dónde:** `curseforge/manifest.rs:112`.
   - **Arreglo:** no sobrescribir `options.txt` ni `servers.dat` si ya existen. **Tamaño:** pequeño.
6. **Las extensiones en mayúsculas (`Foo.JAR`) dan "Missing" falsos [C, poco frecuente],** y los jars en subcarpetas de `mods/` no se verifican.
   - **Dónde:** `src-tauri/src/modpack/integrity.rs:125`; `manifest.rs:140`. **Tamaño:** pequeño.
7. **El ZIP temporal no se borra si hay un error temprano, y los hashes se comparan distinguiendo mayúsculas [C].**
   - **Dónde:** `src-tauri/src/launcher.rs:294`, `:412`, `:448`, `:457`, `:462`; `src-tauri/src/main.rs:649`. **Tamaño:** pequeño.
8. **La carga del catálogo de Supabase no tiene tiempo límite [S]:** la pantalla inicial puede quedarse cargando para siempre.
   - **Dónde:** `src/services/launcherService.ts:238-248`.
   - **Arreglo:** un timeout con `AbortController`. **Tamaño:** pequeño.
9. **Usuarios de Windows con tildes o ñ en el nombre (p. ej. "José") [S].**
   - En Rust las rutas están bien, pero no se ha podido comprobar cómo construye `lyceris` el classpath. Forge y Java antiguos fallan con rutas no ASCII.
   - **Arreglo:** hacer una prueba en una cuenta con tilde y, a largo plazo, permitir elegir la carpeta de datos.
10. **Linux/macOS: el runtime de Java podría descargarse sin permiso de ejecución [S].**
    - **Dónde:** `src-tauri/src/parallel_download.rs:502-503`.

Login y seguridad (no bloqueantes):

11. **`setSession` no se espera:** con red lenta, la interfaz puede mostrar "sin sesión" justo después de iniciar sesión [S].
    - **Dónde:** `src/services/authService.ts:225-243`, `:538-553`, `:1205-1223`; `LauncherContext.tsx:578-584`.
    - **Arreglo:** hacer `await` con timeout o reaccionar a `SIGNED_IN`. **Tamaño:** pequeño.
12. **Si se cancela el login, se acumulan listeners y servidores OAuth [C].**
    - No hay tiempo límite, y un cuerpo malformado tumba el servidor sin responder.
    - **Dónde:** `src/services/authService.ts:281`, `:381`, `:574`; `src-tauri/src/oauth.rs:55-56`, `:90`. **Tamaño:** pequeño.
13. **Cerrar la sesión de Microsoft también cierra la de LuminaKraft/Discord [C].**
    - **Dónde:** `src/components/Settings/MicrosoftAuth.tsx:107`. **Tamaño:** pequeño.
14. **La clave HMAC de integridad es pública [C].** Cualquiera puede volver a firmar `instance.json`.
    - **Dónde:** `src-tauri/src/modpack/integrity.rs:28`.
    - **Recomendación:** no confiar en ella como anti-trampas; aplicar el control en el servidor (online-mode y un plugin que compruebe la lista de mods).
15. **Los tokens de Microsoft se guardan en texto plano en `localStorage` [C].**
    - **Dónde:** `src/services/authService.ts:413-418`.
    - **Arreglo:** guardarlos en el llavero del sistema (crate `keyring`). **Tamaño:** mediano.
16. **Comandos demasiado amplios [C]:** `get_file_as_data_url` lee cualquier ruta y `open_url` abre cualquier esquema.
    - **Dónde:** `src-tauri/src/main.rs:300-333`, `:915-922`.
    - **Arreglo:** limitar a imágenes dentro de las carpetas de la app y a URLs `https://`. **Tamaño:** pequeño.
17. **La protección anti-trampas es parcial [C]:** con `allow_custom_mods=true` se salta toda la verificación, incluidos resourcepacks y rutas protegidas.
    - **Dónde:** `src-tauri/src/main.rs:695`. **Tamaño:** pequeño.

Lo que sobra o complica (zoom-out):

18. **"Modpacks publicados" (publicar y editar) se muestra a todos los jugadores [C]** y lleva a un muro de "Discord obligatorio".
    - **Dónde:** `src/components/Layout/Sidebar.tsx:69`; `src/App.tsx:191-307`.
    - **Arreglo:** ocultarlo si `userPermissions.canManage` es falso (`LauncherContext.tsx:392-399`). Lo mismo para la importación de ZIP (`MyModpacksPage.tsx:561`). **Tamaño:** pequeño.
19. **El historial de versiones permite volver a una versión anterior [C],** con lo que el jugador queda incompatible con el servidor.
    - **Dónde:** `VersionsSection.tsx:181-195`; `src/services/launcherService.ts:1512-1574`.
    - **Arreglo:** ocultarlo para el modpack del servidor. **Tamaño:** pequeño.
20. **El catálogo de otros modpacks compite con el del servidor [C],** y las tarjetas de Inicio/Explorar muestran "Instalado" en gris, sin botón Jugar.
    - **Dónde:** `HomePage.tsx:124-148`; `ModpackCard.tsx:123-129`; `ModpackActions.tsx:120-127`.
    - **Arreglo:** fijar el modpack del servidor como portada con Instalar/Jugar. **Tamaño:** pequeño-mediano.
21. **Código de instalación duplicado o muerto [C].**
    - Hay 4 comandos de instalación con 2 nombres de evento de progreso distintos (`main.rs:401-509`).
    - `LauncherService.installModpack` está muerto (`launcherService.ts:773-834`).
    - `installModpackVersion` va por otra ruta y no informa de mods fallidos.
    - Hay 7 comandos registrados que nadie usa (`main.rs:1555-1599`).
    - Cada arreglo hay que hacerlo dos veces.
    - **Arreglo:** dejar un solo comando y un solo evento. **Tamaño:** mediano.
22. **Dos comprobadores de actualizaciones del launcher [C].**
    - **Dónde:** `Sidebar.tsx:38-60` frente a `updateService` (`App.tsx:73-129`).
    - **Arreglo:** que Sidebar lea de `updateService`. **Tamaño:** pequeño.
23. **La sincronización de roles de Discord retrasa la carga del catálogo [C],** con un `sleep` de 500 ms.
    - **Dónde:** `src/contexts/LauncherContext.tsx:304-312`; `src/services/authService.ts:948-950`.
    - **Arreglo:** ejecutarla después de `refreshData`. **Tamaño:** pequeño.
24. **El límite de descargas anónimas cuenta también los intentos fallidos [C en la llamada; S en el valor].**
    - El texto de la interfaz dice 3 por hora. Un jugador con dos fallos se queda bloqueado y se le pide Discord. Si el límite es por IP, varios jugadores de la misma casa chocan entre sí.
    - **Dónde:** `src/contexts/LauncherContext.tsx:884-901`; `src/services/launcherService.ts:1339`; `src/locales/en/common.json:699`.
    - **Arreglo:** eximir el modpack del servidor o contar solo las descargas completadas. **Tamaño:** pequeño.
    - *(Duplicado menor: hay dos componentes `ConfirmDialog` en `src/components/` y `src/components/Common/`.)*

Ideas de alto impacto (inventive) que no aparecen arriba:
- **Conexión automática al servidor:** hoy el jugador tiene que escribir la IP, porque `modpack.ip` solo se usa en servidores vanilla (`ModpackActions.tsx:259-267`, `ModpackInfo.tsx:76`).
  - **Opción sin código:** incluir un `servers.dat` en los overrides.
  - **Opción con código:** fusionarlo en la instalación o pasar `--quickPlayMultiplayer` **[S: no está comprobado que `lyceris` acepte argumentos extra]**.
- **Estado del servidor** (online, jugadores, versión) en la página del modpack. **Tamaño:** mediano.

---

## Plan de acción: los 10 primeros arreglos, en orden

1. **🔴-1:** no caer a offline sin avisar cuando falla la renovación de Microsoft; pedir que se vuelva a iniciar sesión. `src-tauri/src/minecraft.rs:265-290`. *(pequeño)*
2. **🔴-2:** hacer fallar la instalación (o reintentar) cuando falla un lote de CurseForge, y no limpiar con listas incompletas. `src-tauri/src/modpack/curseforge/downloader.rs:134-179`. *(pequeño)*
3. **🔴-6, parte de contenido:** comprobar con una instalación limpia que el modpack del servidor no tiene mods fallidos, metiendo en `overrides/mods/` los que no se pueden distribuir. Incluir también `servers.dat` en los overrides. *(pequeño, sin código)*
4. **🔴-5 y 🟠-11:** descargar a `.part` y renombrar tras validar; dejar de ignorar los errores de extracción y copia. `src-tauri/src/utils/downloader.rs:52-78`, `src-tauri/src/modpack/extraction.rs:76-78`, `curseforge/manifest.rs:110-112`. *(pequeño)*
5. **🔴-3:** poner límite a los bucles de reintento (hash y red) y añadir un botón Cancelar. `curseforge/downloader.rs:387-413`, `src-tauri/src/launcher.rs:331-337`. *(mediano)*
6. **🔴-4 y 🟠-12:** cambiar los timeouts totales por `read_timeout`, reintentar cada archivo y clasificar los errores de red por tipo. `src-tauri/src/parallel_download.rs:282-284`, `src-tauri/src/utils/downloader.rs:17`. *(mediano)*
7. **🔴-8:** revisar la RLS de `users` y las edge functions (`userId` en el cuerpo) antes de abrir; bloquear las columnas de privilegios. `src/services/authService.ts:446-452`, `:1146-1149`. *(mediano)*
8. **🔴-7:** hacer obligatoria la actualización del modpack del servidor antes de Jugar, con su propio mensaje en lugar del anti-trampas. `ModpackActions.tsx:186-194`, `src-tauri/src/main.rs:647-656`. *(pequeño-mediano)*
9. **🟠-1, 🟠-3 y 🟠-6:** pasar todos los errores por un único `presentActionError` traducido, mostrar un diálogo cuando el juego crashea (código de salida) y arreglar el botón de ayuda (`open_url`). `src/contexts/LauncherContext.tsx:978-1160`, `src-tauri/src/minecraft.rs:613-666`, `src/components/UnknownErrorModal.tsx:87`. *(mediano)*
10. **🟠-8, 🟠-13 y 🟠-7:** bloqueo contra doble instalación, "Reintentar instalación" en lugar de "Reparar" cuando no hay metadatos, y log del launcher en archivo con exportación. `src/contexts/LauncherContext.tsx:886-914`, `src-tauri/src/main.rs:517-520`, `src-tauri/src/main.rs:2`. *(pequeño + mediano)*

**Antes de abrir, hacer una prueba en un PC Windows limpio con:**
- una cuenta Microsoft con Minecraft y otra sin él;
- un usuario de Windows con tilde en el nombre;
- red lenta o un corte a mitad de la instalación;
- el token de Microsoft caducado (editar `exp` en `localStorage`);
- un crash provocado (RAM a 512 MB);
- una actualización del modpack publicada con jugadores ya instalados.
