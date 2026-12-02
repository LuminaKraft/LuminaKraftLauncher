# Revisión de descargas, importación e instalación

Fase 1 (solo lectura). Objetivo: instalar, actualizar e importar modpacks lo más rápido posible
y que con WiFi mala o intermitente el launcher reintente, reanude y se recupere solo.

Este documento lo revisaron 3 agentes de EGM (precisión técnica, alcance/simplicidad y
preparación para implementar); sus correcciones están integradas.

**Criterio de éxito global** (para medir en la fase 2): con 2 % de pérdida de paquetes y cortes de
10 s, un pack de ~150 mods se instala sin intervención del usuario en ≥ 95 % de los intentos, y
con red buena el tiempo total no empeora.

Alcance revisado: `utils/{downloader,net}.rs`, `parallel_download.rs`,
`modpack/{curseforge,modrinth}/{downloader,processor,manifest}.rs`, `modpack/{extraction,integrity}.rs`,
`launcher.rs`, `minecraft.rs`, `java_runtime.rs`, `main.rs` (comandos relacionados),
`src/services/launcherService.ts`, `src/contexts/LauncherContext.tsx`,
`src/components/Settings/SettingsPage.tsx`, `src/utils/concurrency.ts`, `known-errors.json`.
No revisado: `modpackManagementService.ts` (publicación a R2), el código interno de Lyceris
(instalación del loader), el uso de `isAutoRetryable` en la UI. **Nada está medido todavía.**

## 1. Cómo funciona hoy

Una instalación (`launcher.rs`) va en este orden, todo **en serie**:

1. Minecraft + loader en `meta/` (compartido), solo si falta (`launcher.rs:355-407`).
2. Descarga del ZIP del modpack con reanudación (`launcher.rs:441-545`). Si es un archivo local,
   se **copia** a `temp/` (`launcher.rs:438`).
3. Extracción **completa** del ZIP a una carpeta temporal dentro de la instancia
   (`curseforge/processor.rs:45,66-74`).
4. CurseForge: metadatos de mods en lotes de 50 por el proxy de Supabase
   (`curseforge/downloader.rs:82-212`). Modrinth: las URLs ya vienen en el manifest.
5. Descarga de mods en paralelo (10 por defecto) con `.part` + rename + mirrors.
6. Limpieza, copia de overrides, integridad, `instance.json`.

Ya está bien (no tocar): reanudación con `Range` y validación de `Content-Range`, `.part` + rename
(`utils/downloader.rs:94-174`), mirrors de CurseForge, `Retry-After` en 429, errores de disco
separados de los de red, timeouts de inactividad (no totales), `error_chain` (`utils/net.rs`),
guard del ZIP temporal, mods fallidos listados en vez de abortar la instalación.

## 2. Hallazgos

### 2.1 Velocidad

| # | Hallazgo | Evidencia |
|---|----------|-----------|
| V1 | **Un `reqwest::Client` nuevo por cada archivo**: cada mod paga DNS + TCP + TLS. | `utils/downloader.rs:41-49,189` |
| V2 | Otros clientes sueltos: uno por llamada a `fetch_mod_files_batch` (fuera del bucle de lotes), uno por **cada** archivo fallido de Modrinth, y los de `parallel_download.rs:284`, `java_runtime.rs:259`, `minecraft.rs:178`, `share_log.rs:309`, `main.rs:1166,1183`. Tienen configuraciones distintas a propósito (ver Q1). | `curseforge/downloader.rs:64`, `modrinth/downloader.rs:254` |
| V3 | **Hash síncrono dentro de tareas async**: `verify_file_hash` (Lyceris, I/O bloqueante) se llama 2 veces por mod en hilos del runtime. También `is_shader_pack` y `move_to_shaderpacks`. | `curseforge/downloader.rs:409,421,430,465,482-484,237-253`; `modrinth/downloader.rs:95,140` |
| V4 | Cada archivo se **relee entero** para verificar el SHA1 justo después de escribirlo (no se hashea en streaming). | `utils/downloader.rs:52-67` + V3 |
| V5 | `filter_existing_files` hashea **en serie** todos los assets/libs/Java ya presentes (leyendo cada archivo entero). Se repite en cada reintento de red. | `parallel_download.rs:741-761`, llamado en `:363-366` |
| V6 | En `parallel_download` cada archivo se baja **entero a memoria**, se hashea y se escribe con `File::create`: sin `.part`, sin `Range`, sin mirrors. Es un segundo downloader menos robusto. | `parallel_download.rs:496-502,537-563` |
| V7 | **Extracción cuadrática**: por cada entrada del ZIP se reabre el archivo y se re-parsea el directorio central. | `modpack/extraction.rs:59-64` |
| V8 | Se extrae **todo** el ZIP a temporal y luego se **copia** `overrides/` (doble escritura). La temporal está en el mismo volumen, así que un `rename` bastaría. `copy_dir_recursively` está duplicada en los dos `manifest.rs`. | `curseforge/processor.rs:66-74,189`; `curseforge/manifest.rs:96-126`; `modrinth/manifest.rs:114-144` |
| V9 | **Fases en serie**: el ZIP del modpack espera a que acabe Minecraft. Con WiFi mala, dos descargas a la vez compiten por el mismo ancho de banda, así que la ganancia real es pequeña. | `launcher.rs:355-407` vs `:441` |
| V10 | Concurrencia **fija** (10). El slider real del usuario va de **1 a 10** y el valor por defecto es 10: el usuario solo puede bajarla (el tope 20 de `concurrency.ts` es solo un clamp). Cambiarla requiere reiniciar. | `SettingsPage.tsx:622-623`, `concurrency.ts:2-3`, `curseforge/downloader.rs:374`, `modrinth/downloader.rs:50` |
| V11 | Lotes de CurseForge en serie con 500 ms entre lotes (300 mods ≈ 3 s). No vale la pena. | `curseforge/downloader.rs:82,209-211` |
| V12 | Comando `check_curseforge_modpack` descarga el ZIP entero solo para mirar si hay `manifest.json`. Sin llamadas en `src/` ni en el resto del repo (solo registro en `main.rs`). | `main.rs:1004-1034,1793` |
| V13 | `verify_integrity` se llama síncrona (con rayon) dentro de un comando async; en su ruta de error hace `thread::sleep(1,5 s)`. | `main.rs:780,902`, `integrity.rs:215-220,316` |
| V14 | Copia de modpack local con `std::fs::copy` bloqueante en async; `extract_zip` del ZIP plano y `process_overrides` también se llaman síncronos en async. | `launcher.rs:438,648`; `curseforge/processor.rs:189` |
| V15 | **Importar lee el archivo entero en memoria JS** (`readFile` + `JSZip.loadAsync`) solo para leer el manifest. Con packs de cientos de MB o GB es lento y gasta mucha RAM. Rust ya tiene `read_file_from_jar`. | `launcherService.ts:1787-1790`; `launcher.rs:577-579` |
| V16 | Import local: el ZIP se **copia entero a `temp/`** antes de procesarlo, aunque ya es un archivo local (doble escritura de GB). El `TempFileGuard` borraría el original si se procesara en sitio. | `launcher.rs:425-438,217-227` |

### 2.2 Robustez con red mala

| # | Hallazgo | Evidencia |
|---|----------|-----------|
| R1 | Se reintentan también los **404/403/410**: 4 intentos con esperas 2+4+8 s = ~14 s por mirror (~28 s con los 2 de CurseForge) y se ocupa un hueco de concurrencia. | `utils/downloader.rs:19,110-114,161-173` |
| R2 | **Sin jitter** en los reintentos (efecto manada con 10 descargas). | `utils/downloader.rs:18-20`, `parallel_download.rs:485` |
| R3 | Las peticiones de metadatos de Minecraft (version manifest, version JSON, asset index, Java manifest) no tienen reintento propio. | `parallel_download.rs:297-331,611-613` |
| R4 | El reintento global de Minecraft **repite todo** (manifests + V5), hasta 20 veces. | `launcher.rs:364-399` |
| R5 | Los 5xx/429 de Mojang se reportan como `"HTTP 503 ... for ..."`, que `is_network_error_message` **no reconoce**: no se activa la espera de red y el error es fatal. Lo mismo para `"CurseForge API error: HTTP ..."` tras agotar los 5xx del proxy. | `parallel_download.rs:544`, `utils/net.rs:26-49`, `launcher.rs:380`, `curseforge/downloader.rs:165` |
| R6 | En `parallel_download` un archivo que falla 3 veces **aborta toda la instalación** de Minecraft; `tokio::join!` deja seguir a las otras 3 categorías hasta el final. | `parallel_download.rs:386-429` |
| R7 | `parallel_download` escribe sin `.part`: un corte deja un archivo truncado (se repara por hash, con el coste de V5). | `parallel_download.rs:500-501` |
| R8 | Espera tras error de conexión en el proxy de CurseForge: 0,2/0,4/0,6/0,8 s (~2 s en total). El bucle de espera de red de `:323-359` es **código muerto** en el flujo real (el procesador pasa `pre_fetched_infos`); solo cuenta el de `:597-627`. | `curseforge/downloader.rs:169-175,323-359,597-627` |
| R9 | Instalación de Temurin (solo si el usuario elige esa distribución): una sola pasada, sin reintento ni `Range`; empieza de cero y borra restos. El Java por defecto (Mojang) pasa por `parallel_download` (V6/R7). | `java_runtime.rs:274-298,502-523` |
| R10 | Esperas apiladas por mod: `download_file` (4 × mirrors) + **una** espera de 5 s (`MAX_NETWORK_WAITS = 2` con `< 2`) + hasta 5 reintentos por hash, **cada uno re-descargando el archivo entero**. Sin presupuesto de tiempo por archivo. | `curseforge/downloader.rs:473-546`; `modrinth/downloader.rs:127-192` |
| R11 | `fetch_mod_files_batch` **reinicia desde el lote 1** en cada espera de red y un lote fallido aborta todo, sin conservar los lotes ya obtenidos. | `curseforge/downloader.rs:228-231,598-627` |
| R12 | La reanudación del ZIP no valida que el contenido remoto siga siendo el mismo (sin `If-Range`/ETag): si cambió de versión el `.part` se mezcla y solo se detecta si hay `file_sha256`. | `utils/downloader.rs:97-101,115-117` |
| R13 | `parallel_download` retiene el permiso de descarga durante el `sleep` del reintento; Modrinth hace una llamada de API (timeout 10 s) con un permiso retenido al registrar un fallo. | `parallel_download.rs:471-488`, `modrinth/downloader.rs:182,221-223` |
| R14 | Los mods que fallan por red se **listan y se pide acción manual**: no hay una pasada de reintento automática al final de la cola, que es cuando la red suele haberse recuperado. | `curseforge/downloader.rs:530-543`, `FailedModsDialog.tsx` |

### 2.3 Errores y UX

| # | Hallazgo | Evidencia |
|---|----------|-----------|
| U1 | Mientras baja el ZIP del modpack el progreso **se queda en 75 %** (no hay callback de bytes). Con WiFi lenta parece colgado. | `launcher.rs:458-465`, `utils/downloader.rs:52-67` |
| U2 | El backend no emite `downloadSpeed` (cero coincidencias en `src-tauri`). El ETA se calcula en el frontend a partir de porcentajes de fases distintas y salta. | `LauncherContext.tsx:140-187`, `ModpacksPage.tsx:324-325` |
| U3 | El reducer **muta** el estado (`currentState.lastEtaSeconds = ...`). | `LauncherContext.tsx:184` |
| U4 | El mensaje "esperando red" existe para el ZIP, Minecraft y la consulta de CurseForge, pero **no** durante la descarga de mods (la fase más larga) ni para los 5xx de R5. Entradas de red en `known-errors.json:121-137,370-401`. | `launcher.rs:391,528`, `curseforge/downloader.rs:345,618` |
| U5 | La reanudación del ZIP solo sobrevive a un kill duro: `TempFileGuard::drop` borra también el `.part` al salir. En mods, `download_file` usa `keep_partial = false`: tras un fallo normal no queda `.part`. No hay pausa manual. | `launcher.rs:217-227`, `utils/downloader.rs:210-212` |
| U6 | Si falta información en el manifest al importar, se usan valores por defecto silenciosos (`1.20.1`, forge `47.0.0`), que pueden instalar un loader erróneo. Es robustez, fuera del alcance de este informe. | `launcherService.ts:1821-1823` |

### 2.4 Pruebas

- Cubierto: `utils/downloader.rs` (9 tests con un servidor TCP propio), `extraction.rs` (2), `net.rs` (3).
- **Sin cobertura**: `parallel_download.rs` (0), los downloaders de modpacks (1 test de shader pack),
  429 con `Retry-After`, servidor lento, concurrencia, extracción masiva, corte de red en el flujo completo.
- **Limitación del helper actual**: `serve`, `serve_resumable` y `serve_status` atienden de uno en uno
  y responden con `Connection: close`. No sirven para medir reutilización de conexiones ni
  concurrencia real. Hace falta T0 (ver 3.0).
- Las URLs de Mojang son constantes (`parallel_download.rs:267-269`): hay que hacerlas
  parámetros para poder probar `install_minecraft_parallel` contra un servidor local.

## 3. Plan propuesto

Leyenda: impacto A/M/B, riesgo A/M/B, esfuerzo S (horas) / M (1-2 días) / L.
**Toda mejora debe dejar en verde** `npm run lint`, `npm run test`, `cargo clippy --all-targets -- -D warnings`
y `cargo test`, y llevar su test.

### 3.0 Decisiones que se fijan aquí (la fase 2 las sigue salvo que haya razón escrita)

1. **Q1 clientes**: un cliente compartido **solo para descargas de archivos** (sin timeout total,
   UA actual, `connect_timeout` 10 s, `read_timeout` 30 s). El proxy de CurseForge, la API de Modrinth,
   Java (política de redirects con allowlist) y Mojang conservan su cliente propio (con su timeout y UA).
   En producción es un `static OnceLock<Client>`; **en `cfg(test)` se construye uno por llamada**
   para no atar el pool al runtime de cada `#[tokio::test]`.
2. **Q4 jitter**: sin crate nuevo (hash de nanosegundos de `SystemTime`); la fuente se inyecta
   (`fn backoff_with(attempt, rand: f32)`) para que el test sea determinista. Sin "mínimo de 1 s":
   la base de test (10 ms) no cambia. `parallel_download.rs` reutiliza ese mismo `backoff`.
3. **Q8 versión mínima**: ampliar `is_network_error_message` con las cadenas exactas
   `"http 408"`, `"http 429"`, `"http 500"`, `"http 502"`, `"http 503"`, `"http 504"` (y el texto que
   genera cada sitio), y mantener un test de mensajes que **no** deben ser de red: `HTTP 404`,
   `SHA1 mismatch`, `DISK_WRITE_ERROR`, `No space left`. El enum tipado queda fuera de esta ronda.
4. **Q9 progreso**: función nueva `download_file_with_progress` (no se toca la firma de `download_file_from`);
   los bytes de una reanudación cuentan; la velocidad viaja en el mensaje
   (`progress.downloadingModpackFiles|{hecho}|{total}|{bytes_por_s}`) y se pinta con el campo `downloadSpeed`
   que el frontend ya tiene; claves i18n en/es. Rango 70-78 %; el 78 % de "verificando" se mantiene.
5. **M1 hash**: `enum ExpectedHash { Sha1(String), Sha256(String) }` y función nueva `download_file_verified`;
   el MD5 de CurseForge se sigue ignorando (sin cambio de semántica). Si no coincide: se borra el `.part`,
   error con texto que **no** sea de red (`SHA1 mismatch`) y se reintenta como hoy (`hash_retries`).
   El hash de integridad v2 **no** reutiliza el hash en streaming: se sigue calculando sobre el archivo final.
6. **M2 downloader unificado**: `parallel_download` llama a `download_file_from` (una URL, sin mirror).
   Se elimina `write_semaphore` y se mantiene `DownloadConfig.max_concurrent_writes` solo como campo
   ignorado documentado (o se retira junto con el ajuste en `minecraft.rs:248-254`). El reintento por
   archivo queda en el del downloader (4); se quita el `MAX_FILE_ATTEMPTS`. `filter_existing_files`
   ignora los `*.part`.
7. **M3a**: un archivo de Minecraft que falla se reintenta **al final**; si aún falla, la instalación falla
   y `mark_libraries_installed` **no** se llama. **M3b** (escaneo en paralelo) va aparte y sigue haciendo
   **SHA1 completo** (nada de comprobar solo el tamaño).
8. **M5 presupuesto**: por **inactividad sin progreso** (90 s sin recibir bytes en todos los mirrors y
   esperas), no por tiempo total, para no matar un mod grande que sí avanza. Al agotarse, el `.part` se
   borra y el mod pasa a la lista de fallidos con un texto que no activa `is_network_error_message`.
9. **M7**: se mueve a `spawn_blocking` conservando el reintento de 1,5 s (existe por el antivirus);
   `verify_integrity` no cambia de firma.

### 3.1 T0 y rápidas/seguras

| ID | Mejora | Impacto | Riesgo | Esf. | Archivos | Criterio de aceptación |
|----|--------|---------|--------|------|----------|------------------------|
| **T0** | **Servidor de pruebas compartido** (`utils/test_server.rs`, `#[cfg(test)]`, declarado en `utils/mod.rs`): concurrente, con keep-alive, y modos: lento (throttle), corte tras N bytes, 429 con `Retry-After`, 503 las N primeras veces, latencia fija, "no responde nunca", límite de conexiones simultáneas, contador de conexiones TCP aceptadas. Migrar los helpers actuales. | A (habilita todo) | B | M | `utils/downloader.rs` (tests), nuevo módulo | Los 9 tests existentes pasan sin cambios de aserciones; un test propio comprueba que cuenta conexiones y respeta el límite. |
| Q8 | Clasificar 5xx/429 como transitorios (versión mínima de 3.0). (R5) | A | B | S | `utils/net.rs`, `parallel_download.rs`, `curseforge/downloader.rs` | Con 503 en la primera pasada de Mojang el flujo espera red y reintenta; test de mensajes que siguen sin ser de red. (Requiere URLs de Mojang parametrizables.) |
| Q5 | **`get_json_with_retry`** (3 intentos, backoff con jitter; cubre `send()` y `json()`) para los 4 metadatos de Mojang; el proxy de CurseForge pasa a la misma espera creciente, conservando sus ramas 401/403/429. Además, conservar los lotes ya obtenidos en `fetch_mod_files_batch` al reintentar. (R3, R8, R11) | A | B | S-M | `parallel_download.rs`, `curseforge/downloader.rs` | Test: el servidor falla las 2 primeras peticiones del manifest y la instalación continúa; un lote fallido no repite los anteriores. |
| Q3 | **No reintentar HTTP no transitorios**: reintenta 408/425/429/5xx y errores de red; 401/403/404/410/451 fallan al instante y pasan al mirror. 416 conserva su rama. El mensaje final cuenta intentos reales. (R1) | M | B | S | `utils/downloader.rs` | Un 404 = 1 petición por URL (hoy 4). Se actualizan `http_errors_are_not_reported_as_network_errors` (hits = 1) y `falls_back_to_the_next_mirror`. |
| Q4 | **Jitter ±25 %** con fuente inyectable (3.0). (R2) | M | B | S | `utils/downloader.rs`, `parallel_download.rs` | N llamadas con valores inyectados quedan dentro de [0,75·b, 1,25·b] y hay ≥ 2 valores distintos. |
| Q1 | **Cliente de descargas compartido** (3.0). (V1, V2) | A | B-M | S | `utils/downloader.rs`, `modrinth/downloader.rs` (cliente de `fetch_version_info_by_hash`) | Con T0: N descargas al mismo host usan ≤ concurrencia conexiones TCP (hoy N). |
| M5 | **Presupuesto de inactividad por archivo** (3.0). (R10) | A | B | S-M | `curseforge/downloader.rs`, `modrinth/downloader.rs` | Con "no responde nunca", un mod falla en ≤ ~90 s y el resto se instala. |

### 3.2 Robustez estructural

| ID | Mejora | Impacto | Riesgo | Esf. | Archivos | Criterio de aceptación |
|----|--------|---------|--------|------|----------|------------------------|
| M2 | **`parallel_download` sobre `download_file_from`** (3.0). Es una sustitución, no un downloader nuevo; no depende de M1. (V6, R7, R13) | A | M | M | `parallel_download.rs`, `minecraft.rs`, `utils/downloader.rs` | Corte a mitad de un archivo grande → el siguiente intento continúa por `Range`; ningún archivo truncado en su ruta final; sin permisos retenidos durante el sleep. Contador de bytes retenidos por tarea acotado (no crece con el tamaño del archivo). |
| M3a | **Tolerancia a fallos de Minecraft** y reintento solo de los fallidos al final (3.0). Acorta el bucle externo de `launcher.rs:364` para que no repita manifests ni escaneo. (R4, R6) | A | M | M | `parallel_download.rs`, `launcher.rs` | Un archivo que falla 3 veces no aborta el resto: se reintenta al final; si persiste, error y Minecraft **no** queda marcado como instalado. |
| M10 | **Pasada final automática de mods fallidos por red**: al terminar la cola, reintentar una vez los fallidos con causa de red antes de mostrar el diálogo. (R14) | A | B | S | `curseforge/downloader.rs`, `modrinth/downloader.rs` | Con servidor que corta las primeras N peticiones, el pack termina con 0 fallidos sin intervención; los 404 reales siguen en la lista. |
| Q9 | **Progreso real del ZIP** y velocidad (3.0). (U1, U2) | M | B | S-M | `utils/downloader.rs`, `launcher.rs`, `launcherService.ts`, `LauncherContext.tsx`, `locales/*` | Test de backend: el callback se invoca ≥ N veces con bytes crecientes y cuenta la reanudación; en UI el porcentaje avanza y muestra MB/s. Los reintentos ya no vuelven a emitir 75 %. Ordenar antes que Q10 (ambos tocan el reducer). |

### 3.3 Velocidad e importación

| ID | Mejora | Impacto | Riesgo | Esf. | Archivos | Criterio de aceptación |
|----|--------|---------|--------|------|----------|------------------------|
| Q11 | **Leer el manifest al importar en Rust** (`read_file_from_jar` vía un comando Tauri nuevo) en vez de `readFile`+JSZip. (V15) | A (packs grandes) | B | S-M | `main.rs`, `launcherService.ts` | Importar un pack de 1 GB no sube la RAM del proceso JS más que unos MB; mismo manifest parseado que antes. |
| M9 | **Procesar el ZIP local desde su origen** sin copiarlo a `temp/`; el guard no debe borrar nunca un archivo del usuario. (V16) | A (packs grandes) | M | M | `launcher.rs` | Tras importar, el archivo original sigue intacto y no hay copia de GB en `temp/`; tests del guard (borra solo lo descargado). |
| M8 | **Overrides con `rename`** (mismo volumen) en vez de copiar, en una sola función compartida (hoy duplicada), conservando `is_player_settings_file` y el orden limpieza → overrides. (V8) | M-A | B-M | S-M | `curseforge/manifest.rs`, `modrinth/manifest.rs` | El resultado en la instancia es idéntico byte a byte; los archivos de ajustes del jugador no se pisan; fallback a copia si `rename` falla. |
| Q6 | **Extracción lineal**: un `ZipArchive` por hilo (`for_each_init`/`map_init`). Los fallos de apertura se registran por entrada, igual que hoy. (V7) | M-A | B | S | `modpack/extraction.rs` | Test de CI: extracción idéntica byte a byte, con entradas de directorio vacías y rutas con `..`. Benchmark `#[ignore]` (release) con 5 000 entradas. |
| M1 | **Hash en streaming** (`download_file_verified`, 3.0). Quita la segunda lectura (V4) y evita que un archivo corrupto llegue a su ruta final. El ZIP necesita SHA256 en streaming y debe seguir produciéndose el `zip_sha256` de integridad. | A | M | M | `utils/downloader.rs`, `curseforge/downloader.rs`, `modrinth/downloader.rs`, `launcher.rs`; `manual_mods.rs` debe seguir compilando | Hash correcto → OK sin releer; hash incorrecto → no existe el archivo final ni el `.part`. Contador de lecturas de disco por mod: 0 en descarga nueva, 1 si ya existía. Confirmar que integridad ignora `*.part`. |
| M3b | **Escaneo de assets existentes en paralelo** (`spawn_blocking` + rayon, bloques de 64 KB, SHA1 completo). (V5) | M-A | B-M | S-M | `parallel_download.rs` | Mismo resultado que el escaneo serie; tiempo CPU menor con dataset fijo de 3 000 archivos (comparado contra el baseline, no contra un múltiplo fijo). |

### 3.4 Higiene (al final)

| ID | Mejora | Notas |
|----|--------|-------|
| Q2 | `verify_file_hash_async` (envoltorio con `spawn_blocking`) y mover `is_shader_pack`/`move_to_shaderpacks`/`extract_zip` plano/`process_overrides` a `spawn_blocking`. Se queda la versión síncrona para `manual_mods.rs`. M1 elimina las comprobaciones posteriores, así que Q2 solo importa mientras M1 no llegue. Criterio: contador de hilos bloqueados, no un temporizador de 20 ms (flaky en CI). |
| Q7 | Borrar `check_curseforge_modpack`. Antes: grep también en `src-tauri/capabilities/` y `docs/`; confirmar que `download_file` sigue en uso (sí, `curseforge/downloader.rs:480`). |
| Q10 | ETA por fase (fase = `step`; reinicia el historial al cambiar) y sin mutar el reducer; exportar el reducer para testearlo con Vitest. Criterio numérico: salto máximo entre dos ETAs consecutivos acotado. Va después de Q9. |
| M7 | `verify_integrity` en `spawn_blocking` (3.0). Criterio: test tokio `current_thread` donde un temporizador paralelo sigue disparando mientras corre la verificación. |
| M11 | Opcional: `If-Range`/validadores para reanudar el ZIP solo si el remoto no cambió. (R12) |

### 3.5 Descartado en esta ronda (y por qué)

- **M4** (metadatos de CurseForge mientras se extrae): ahorra segundos (V11), añade concurrencia y obliga a sacar `override_paths` de las entradas del ZIP.
- **M6 / AIMD**: sobreingeniería sin medición. Alternativa simple si hace falta tras medir: bajar el valor por defecto (p. ej. 6) o reducir permisos tras N timeouts seguidos. El slider solo permite 1-10.
- **B1** (solapar fases): con WiFi mala las dos descargas se reparten el mismo ancho de banda; coste alto en progreso y cancelación.
- **B3** (caché compartida entre packs): hardlinks entre volúmenes, riesgo anti-cheat si un pack modifica el archivo de otro; no ayuda a la WiFi mala.
- **B4** (pausa/reanudación persistida): ya cubierta de forma implícita por `.part` y por hash.
- **B2** completo (extraer overrides sin temporal): riesgo sobre la limpieza anti-cheat; M8 da la mayor parte del beneficio.

## 4. Qué NO conviene tocar (y por qué)

- **Integridad v2** (`integrity.rs`: qué se hashea, claves con `/`, HMAC y firma). Las mejoras cambian *cuándo/cómo* se calcula un hash, no *qué* se guarda. El hash de integridad se calcula sobre el archivo final; **no** se reutiliza el de streaming.
- **Caché por mtime/tamaño en el arranque** para saltar el rehash: un jugador controla el mtime; debilita el anti-cheat.
- **Verificar assets solo por tamaño**: acepta archivos corruptos del mismo tamaño.
- **Firmas del actualizador, `latest.json`, claves de Tauri.**
- **Formato de metadatos** (`instance.json`, `.part`, `temp_extract_*`): la limpieza de arranque y las actualizaciones dependen de ellos.
- **Orden descarga → limpieza → overrides**: protege los archivos del modpack de la limpieza anti-cheat.
- **Proxy de CurseForge / auth / `verify_jwt`**: es del repo Backend.
- **Tolerancia a fallos de mods** (lista de fallidos + diálogo): evita instalaciones a medias.
- **Cancelación**: los `spawn_blocking` no se pueden abortar (`launcher.rs:146-149`); cualquier mejora que los añada debe contarlo.

## 5. Orden recomendado para la fase 2

1. **T0**.
2. Robustez barata: **Q8, Q5, Q3, Q4, Q1, M5** (Q3, Q4 y Q8 tocan el mismo bucle de `download_from`: misma rama, en ese orden: Q3 → Q4 → Q8).
3. **M2 → M3a → M10 → Q9**.
4. Importación y velocidad: **Q11, M9, M8, Q6**, luego **M1** y **M3b**.
5. Higiene: Q2, Q7, Q10, M7 (y M11 si sobra tiempo).
6. Todo lo de 3.5 solo si la medición lo pide, y consultando antes.

## 6. Medición

Antes de cambiar nada, dos escenarios: **(a)** pack CurseForge de ~150 mods y **(d)** instalación de Minecraft
limpia, cada uno con red buena y con red simulada mala (200 ms de latencia, 2 % de pérdida, cortes de 10 s;
Clumsy en Windows, `tc netem` en Linux). Además, importar un pack grande (≥ 500 MB) para V15/V16.
Métricas: tiempo por fase, conexiones TCP abiertas, tasa de éxito sin intervención, mods fallidos,
memoria pico. Los criterios de T0, Q3, Q5, Q8 y M2 son además su propia medición. Dejar los números
antes/después en este documento.

## 7. Incertidumbres declaradas

- Impactos estimados desde el código, sin medir.
- No se revisó el interior de Lyceris (¿descarga el loader en serie?) ni `isAutoRetryable` en la UI.
- Q7 se apoya en un grep de `src/` (no detecta `invoke` con nombre construido dinámicamente).
- "WiFi mala" no tiene una definición única: los escenarios de la sección 6 son una propuesta.

## 8. Resultado de la fase 2

Rama `perf/descargas-robustas` (un commit por mejora, todos con lint, Vitest, `cargo clippy --all-targets -D warnings`
y `cargo test` en verde; los tests de Rust pasaron de 157 a 207). No se tocó la integridad v2, las firmas ni el formato de metadatos.

### 8.1 Hecho

| ID | Qué se hizo | Cómo se comprueba |
|----|-------------|-------------------|
| T0 | Servidor de pruebas local, concurrente y con keep-alive (`utils/test_server.rs`): cortes, 429/503, lento, silencio, límite de conexiones, cuerpos POST. Los 9 tests de descarga existentes lo usan sin cambiar aserciones. | 8 tests propios |
| Q3 | 404/403/410 ya no se reintentan (pasan al mirror); 408/425/429/5xx sí. El mensaje cuenta intentos reales. | 404 = 1 petición (antes 4); 503 = 4 |
| Q4 | Jitter ±25 % con contador atómico; `Retry-After` se respeta tal cual. | rango y valores distintos |
| Q8 | 408/425/429/500/502/503/504 cuentan como fallos de red en los bucles de espera (`net.rs`). Versión mínima, sin enum tipado. | positivos y negativos (404, 403, disco, hash, aviso de límite de CurseForge) |
| Q5 | `get_json_with_retry` para los 4 metadatos de Mojang; los lotes de CurseForge ya recibidos se conservan al reintentar. | sobrevive a 2 fallos y a un corte; reintento pide 4 lotes en vez de 6 |
| Q1 | Cliente compartido para descargas de archivos (en tests, uno por llamada); la API de Modrinth tiene el suyo. Mojang, Java y el proxy de CurseForge conservan el suyo. | 6 archivos → 1 conexión (antes 6) |
| M5 | Presupuesto de inactividad: 90 s sin recibir bytes y el mod falla (borrando el `.part`); un mod grande que sigue llegando no salta. | servidor mudo falla en < 5 s en test; lento pero constante termina |
| M10 | Pasada final automática de los mods perdidos por red (CurseForge y Modrinth). | recupera lo recuperable; lo muerto sigue en la lista de fallidos |
| M2 | `parallel_download` usa el downloader robusto (`.part` + `Range` + rename atómico), SHA1 en hilo aparte con una re-descarga si no coincide, archivos de 0 bytes válidos, un error de disco detiene el resto. Se eliminó el semáforo de escritura y su control en Ajustes (el ajuste guardado se conserva). | corte con `Range`, `.part` previo, hash malo, vacío, disco |
| M3a | Los archivos de Minecraft perdidos por red se reintentan al final; si faltan, error explícito y Minecraft no se marca instalado. Bucle externo de 20 a 4 vueltas. | final pass, fallo con texto de red, 404 sin reintento |
| Q9 | Progreso real del ZIP (72-78 %) con MB y velocidad como detalle (solo números y unidades). | cuenta lo reanudado; lecturas ≤ 4/s; formato |
| Q6 | Extracción: un `ZipArchive` por hilo y no por entrada. | ver 8.2 |
| Q11 | Importar lee solo el manifest en Rust (`read_modpack_manifest`) en vez de cargar el archivo entero en JS. | 3 tests de Rust + test de reinstalación adaptado |
| M9 | Un ZIP local se procesa en su sitio, sin copiarlo a `temp/`; el guard nunca ve el archivo del jugador. | test: el archivo del jugador sobrevive |
| M8 | Los overrides se mueven con `rename` (copia de reserva); función única en vez de dos copias. | reemplaza, respeta ajustes del jugador, reporta errores |
| M3b | Escaneo de assets existentes en paralelo con SHA1 completo, comparación sin distinguir mayúsculas. | ver 8.2 |
| M7 | La verificación de integridad corre en `spawn_blocking`. | el runtime sigue respondiendo |
| Q7 | Eliminado `check_curseforge_modpack` (sin uso en el repo). | grep + clippy |

### 8.2 Mediciones (build debug, Windows; no son números de producción)

| Qué | Antes | Después |
|-----|-------|---------|
| Extraer 5 000 archivos pequeños (3 ejecuciones) | 24,0 / 23,6 / 24,0 s | 7,0 / 7,6 / 7,5 s (≈ 3,2×) |
| Escanear 3 000 archivos de 100 KB ya descargados (3 ejecuciones) | 3,49 / 3,46 / 3,39 s | 0,51 / 0,56 / 0,48 s (≈ 6,6×) |
| Conexiones TCP para 6 descargas al mismo host | 6 | 1 |
| Peticiones por un 404 | 4 por mirror (~14 s de espera) | 1 |
| Lotes de CurseForge pedidos al reintentar (120 mods, un lote falla) | 6 | 4 |

**No medido**: la tasa de éxito de extremo a extremo con red mala simulada (2 % de pérdida, cortes de 10 s) y el
tiempo total de instalación de un pack con red buena/mala. Los tests demuestran cada mecanismo por separado
(reintento, reanudación, pasada final, presupuesto) con el servidor de pruebas, pero eso no es una medición de la
tasa de éxito global del criterio de la sección 0. Hacerla requiere repetir instalaciones reales con Clumsy/`tc netem`.

### 8.3 Pendiente (no hecho a propósito)

- **M1 (hash en streaming)**: descartado tras medirlo (ver 9.3).
- **M11** (`If-Range` al reanudar el ZIP): sigue pendiente.
- **Decisión de concurrencia**: resuelta en 9.3 (se queda en 10).
- **Hecho en la ronda de remate (sección 9)**: Q2, Q10 y U4 (el aviso "esperando red" ya sale también durante la descarga de mods).
- **Smoke test**: ver 8.4.

### 8.4 Smoke test

- **Modrinth (real)**: `e2e_install_modrinth_pack` con Fabulously Optimized 5.4.1 (public, CDN de Modrinth).
  Instala Minecraft 1.20.1 + Fabric y 48 mods, comprueba que todos son jars válidos, que no quedan `.part` ni
  `temp_extract_*`, que una segunda instalación simultánea se rechaza y que un mod añadido por el jugador sobrevive a la
  actualización. Pasó con el código nuevo. También pasó `e2e_cancel_install` (cancelar a mitad de descarga y volver a instalar).
- Hallazgo del e2e: en el build de test el presupuesto de inactividad es de 300 ms (para que los tests sean rápidos), así que
  en la primera pasada varios mods se marcaron como fallidos por la latencia del CDN y **la pasada final los recuperó todos**
  (0 fallidos al terminar). Repetido con el presupuesto real de 90 s (cambio temporal, revertido): 0 errores de inactividad,
  48 mods, ~1 s con Minecraft ya en caché.
- **CurseForge: no probado**. Necesita el proxy local de Supabase con una `CURSEFORGE_API_KEY` propia (ver `CLAUDE.md`), que no
  está disponible en esta máquina. Lo cubren los tests con el servidor local (`final_pass_tests`, `batch_tests`) pero no un pack real.
- **UI de escritorio (`npm run tauri:dev-stable`)**: no se manejó la ventana de Tauri desde aquí, así que el progreso del ZIP
  (72-78 % con MB y velocidad) y el control de escrituras oculto en Ajustes no se han visto en pantalla. Conviene mirarlos a mano.

## 9. Remate: medición con red mala y decisiones

Rama `perf/descargas-remate`. Hecho aquí: **Q2** (hash, detección y movimiento de shaders de CurseForge/Modrinth en
`spawn_blocking`), **Q10** (ETA por fase, `src/utils/progressEta.ts`, y reducer sin mutar, con test Vitest), **U4**
("esperando red" también durante la descarga de mods), herramientas de medición y un fallo real encontrado midiendo.

### 9.1 Cómo se midió

- Pack: Modrinth "Vanilla Perfected 1.0.0+1.20.1" (83 mods, 118 MB). **No** es el pack de ~150 mods de la sección 6.
- Build debug en Windows, test `e2e_measure_modrinth_install` (`--features real-timings`, ignorado por defecto).
- Red mala: `scripts/flaky-proxy.mjs`, proxy CONNECT local con 200 ms de latencia, 2 % de pérdida y un corte de 10 s cada
  45 s. Modo `reset`: el corte cierra los túneles abiertos y rechaza los nuevos (los bytes se pierden). Modo `stall`:
  el corte retiene los bytes (más parecido a Clumsy). **Es una aproximación por encima de TCP, no Clumsy ni `tc netem`.**
- Las configuraciones corrieron **en paralelo en la misma máquina** (cada una con su proxy e instancia), así que los
  tiempos absolutos son comparables entre filas medidas igual, no son números de producción.

### 9.2 Resultados

Red buena (`real-timings`, 3 ejecuciones): 2,3-2,5 s, 0 fallidos, 0 esperas.

| Perfil | Concurrencia | Ejecuciones | Instaladas sin intervención | Mods fallidos | Tiempo |
|--------|--------------|-------------|-----------------------------|---------------|--------|
| reset, **antes** del fix | 10 | 5 | 0/5 | 5-8 | 350-405 s |
| reset, antes | 6 | 5 | 0/5 | 4-6 | 439-450 s |
| reset, antes | 4 | 5 | 0/5 | 3-4 | 484-539 s |
| stall, antes | 10 | 5 | 5/5 | 0 | 370-529 s |
| reset, **después** del fix | 10 (3 instancias) | 6 | **6/6** | 0 | 581-644 s |
| reset, después | 6 | 2 | **2/2** | 0 | 562-568 s |
| stall, después | 10 | 2 | 2/2 | 0 | 362-427 s |

El fallo: el tope de 4 intentos por descarga era acumulativo y no se reiniciaba aunque cada intento trajera bytes
nuevos, de modo que un mod grande cortado 4 veces se daba por fallido (y con él la instalación). Ahora un intento
reanudado que añade datos al `.part` reinicia el contador, y `write_stream_to` vacía el buffer al fallar la lectura.
Test: `a_download_that_keeps_progressing_is_not_given_up_after_four_cuts` (falla sin el fix).

Con el fix la tasa de éxito con cortes pasa de 0/15 a 8/8 en `reset`. **El tiempo sube** (de ~350-400 s a ~580-640 s con
concurrencia 10) porque ya no abandona mods que sí avanzan: espera a la red y los termina. Es el comportamiento buscado.

### 9.3 Decisiones

- **Concurrencia por defecto: se queda en 10.** Antes del fix, bajarla (6 o 4) no evitaba los fallos (4-6 y 3-4) y solo
  alargaba la instalación. Después del fix la diferencia entre 10 (581-644 s) y 6 (562-568 s) es pequeña, con 2 ejecuciones
  de c6 y en paralelo con otras instancias; no justifica cambiar el valor. Tampoco se añade una regla de "reducir tras
  timeouts": los datos no la piden.
- **M1 descartado.** Rehashear tras descargar cuesta ~2,45 s de CPU repartidos en hilos para 118 MB en debug, frente a 2,6 s de
  instalación entera en red buena (en release será bastante menos) y es despreciable con red mala (~400-600 s).
- Q2, Q10 y U4: hechos (arriba).

### 9.4 Lo que NO se pudo hacer ni ver

- **CurseForge no se midió**: no hay `CURSEFORGE_API_KEY` en esta máquina (ver `CLAUDE.md`) y no se pidió.
- **Ventana nativa de Tauri no revisada**: en la UI web de Ajustes solo hay un control de concurrencia (1-10) y ya no aparece el de
  escrituras, pero el progreso del ZIP con MB y velocidad no se vio en pantalla. Conviene mirarlo a mano.
- El pack no es de ~150 mods y el proxy no es Clumsy; el perfil `reset` es más agresivo que una pérdida real de WiFi.
- Build debug: los tiempos de CPU en release serán menores.
- **M11 sigue pendiente.**
