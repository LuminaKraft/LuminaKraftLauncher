# Diseño: Java Temurin, perfiles de JVM, log censurado y menor consumo de la interfaz

> Estado: **implementado** (diseño v3, tras dos pasadas de revisión EGM). Temurin por modpack, perfiles de JVM, log censurado y menor consumo están en el código (ver `docs/pendientes-mejoras.md`, "Estado real a 2026-12-01"). Falta probarlo con el juego abierto.
> Fecha: 2026-11-30 · Rama: `main` · Base: commit `da5f43f`.
> Historial: v1 → revisión EGM (8 revisores: 2 bloqueantes, 20 importantes) → v2 → segunda pasada (4 revisores: 0 bloqueantes, 11 importantes) → v3. Decisiones en el §10.

## 0. Resumen

| Mejora | Sección | Qué cambia para el jugador | Por defecto | Tamaño¹ | Orden |
|--------|---------|----------------------------|-------------|---------|-------|
| 1. Java Eclipse Temurin | §3 | Opción "Usar Java Eclipse Temurin": se descarga al activarla y se usa cuando está listo; si no, el Java de siempre | Desactivada | L | 4.º |
| 2. Perfiles de JVM | §4 | Selector Desactivado / Bajo / Equilibrado / Alto, global y por instancia | `off` (como hoy) | M | 3.º |
| 3. Log censurado | §5 | "Copiar" y "Compartir log" ocultan tokens, IPs, correos y la carpeta de usuario; antes de subir se ve qué se oculta | Activa (ver §2.3) | S | 1.º |
| 4. Menor consumo | §6 | Menos CPU mientras el juego carga y mientras se juega; modo "bajo consumo" opcional | Correcciones activas; modo opcional desactivado | S–M | 2.º |

¹ S ≈ 1 día, M ≈ 2–3 días, L ≈ 4–5 días de trabajo con tests.

Fuera de la primera versión (v1): **GraalVM** (§3.9), **argumentos de JVM libres del usuario** (§4.6) y **actualización automática de Temurin** (§3.6).

### Glosario

- **Runtime de Mojang**: el Java que el launcher ya descarga del manifiesto oficial de Mojang en `meta/java_versions/<component>`.
- **`component`**: nombre de runtime de Mojang (`jre-legacy` = 8, `java-runtime-gamma` = 17, `java-runtime-delta` = 21…), sale del JSON de la versión.
- **Temurin**: OpenJDK de Eclipse Adoptium. Mismo motor (HotSpot) que el de Mojang, con parches más recientes.
- **Flags / argumentos de JVM**: opciones `-X…`/`-XX:…` que se pasan a Java antes de la clase principal. En este documento se usa "argumentos de JVM".
- **Censurar**: sustituir un dato sensible por un marcador (`[REDACTED_TOKEN]`…). En la interfaz se dice "ocultar".

---

## 1. Lo que ya existe y se reutiliza

### 1.1 Java

- `meta.rs`: `MetaDirectories::java_dir` = `<raíz>/meta/java_versions`; `get_java_installations_count` y `get_meta_size` lo recorren.
- `parallel_download.rs::install_minecraft_parallel` descarga el runtime de Mojang en `java_versions/<component>`, verifica **SHA1** por archivo y da permisos de ejecución (`mark_java_executables`). Claves de SO: `windows-x64`, `windows-x86`, `windows-arm64`, `mac-os`, `mac-os-arm64`, `linux`, `linux-i386`. No existe Linux arm64 (cae a `linux` x64).
- **Lyceris 1.1.3** (verificado en el código del crate):
  - `Config` tiene campos públicos (`config.rs:41-55`), así que `runtime_dir` y `custom_java_args` se pueden cambiar entre `install()` y `launch()`.
  - `get_java_path` busca `runtime_dir/<component>/bin/javaw` (Windows), `…/bin/java` (Linux) o `…/jre.bundle/Contents/Home/bin/java` (macOS), y fuera de Windows hace `chmod 0o755` (`config.rs:233-266`).
  - `install()` descarga el runtime de Mojang en `runtime_dir` y ejecuta con él los *processors* de Forge.
  - `launch()` lee el JSON de versión **fusionado** (`config.get_version_json_path()`), y el orden de argumentos es: `-Xmx` → `jvm` del JSON → `custom_java_args` → clase principal (`launch.rs:159-189`). No pone `-Xms`. Sustituye `${…}` también dentro de `custom_java_args`.
  - Solo canaliza **stdout** del juego; **stderr** se hereda y en release acaba en `launcher.log` (`log_file.rs`).
- `preflight.rs::damaged_java_runtimes` detecta runtimes a los que el antivirus quitó `java.exe`.
- `launcher.rs` exige 3 GiB libres antes de instalar (`MIN_FREE_DISK_BYTES`, `free_disk_bytes`).
- `modpack/extraction.rs::extract_zip` ya extrae ZIPs.

### 1.2 Argumentos de JVM y RAM

- `minecraft.rs::launch_minecraft_with_token_refresh` crea un `ConfigBuilder` común y solo pone `.memory(Megabyte(memory_mb))`. Luego hay dos ramas (con y sin loader) que hacen `build()` → `install()` → `launch()`.
- RAM: global (`UserSettings.allocated_ram`) y por instancia (`InstanceMetadata.ram_allocation` / `custom_ram`, comando `update_instance_ram_settings`, UI en `ProfileOptionsModal.tsx`).
- `get_system_memory` devuelve la RAM total.
- **No existe** ningún perfil de rendimiento ni argumento de JVM personalizable.

### 1.3 Logs

- `share_log.rs::share_instance_log(modpack_id)`: lee `latest.log`, aplica `redact_home`, recorta con `fit_to_limits` (24 000 líneas / 9 MiB) y sube a mclo.gs. 6 tests (3 de `redact_home`, 3 de `fit_to_limits`).
- `ShareLogButton.tsx` (en `LogsSection.tsx` y `KnownErrorModal.tsx`): confirmación → subida → copia el enlace. Claves `shareLog.*`.
- `LogsSection.tsx`, botón **"Copiar"**: copia las ≤ 500 líneas en memoria **sin censurar**. "Descargar" guarda `latest.log` en bruto (`read_instance_log`).
- Las líneas llegan por el evento `minecraft-log-<id>`, una emisión IPC por línea (`minecraft.rs:413`).
- Causas de cierre conocidas: `CRASH_PATTERNS` en Rust → `crash_cause:<x>` → `src/utils/knownErrors.ts` (`LOCAL_FALLBACK`) → `KnownErrorModal.tsx`.

### 1.4 Interfaz

- `enableAnimations` (`AnimationContext.tsx`): al desactivarlo inyecta CSS con duración 0,01 ms pero sin `animation-iteration-count: 1`, así que `animate-spin/pulse/ping` (56 usos) siguen repitiéndose.
- `App.css` ya respeta `prefers-reduced-motion` en CSS.
- `hideToTrayOnLaunch` oculta el launcher mientras se juega.
- `LauncherContext.tsx`: `playingCountRef` (número de juegos abiertos), `refreshData` periódico cada 5 min.
- `minecraft::any_game_running()` en Rust.

### 1.5 Observaciones fuera de alcance (no se tocan; quedan como seguimiento)

- `cargo clippy -- -D warnings` **ya falla** en `main` con 47 errores (18× `&PathBuf`, 6× `if` colapsable…).
- `transformUserSettingsForBackend` envía `enableAnimations: … || true` (siempre `true`) y no envía `maxConcurrentDownloads` / `maxConcurrentWrites`.
- `read_instance_log` no llama a `validate_modpack_id`.
- `launcher.log` (que incluye cada línea del juego) se entrega a soporte sin censurar (`open_logs_folder`).
- El repo usa sufijos `_plural`, que i18next v26 ignora (`availableCount_plural`): esos plurales no funcionan hoy.
- `ram_allocation` vacío: el frontend lo trata como `recommended` y Rust como `global`.

---

## 2. Decisiones transversales

### 2.1 Compatibilidad

1. Ningún comando Tauri existente cambia de nombre, parámetros ni respuesta. Solo comandos nuevos.
2. Formato en disco: campos nuevos como `Option<_>` con `#[serde(rename = "camelCase", default, skip_serializing_if = "Option::is_none")]`. Archivos antiguos se leen igual; un launcher antiguo ignora los campos nuevos.
3. Las funciones que **regeneran** `InstanceMetadata` (`launcher.rs:577-596`, `filesystem.rs:459-470`) deben **conservar** `jvm_profile` del metadato anterior. Se hace con una función pura nueva `carry_over_user_fields(old: &InstanceMetadata, new: &mut InstanceMetadata)` (testeada sin red) que en v1 copia solo `jvm_profile`. Si también debe conservar `ram_allocation`/`custom_ram` (hoy se pierden al regenerar) es una pregunta abierta (§9.2): no se cambia sin OK.
4. Ajustes globales nuevos que necesita Rust (`javaDistribution`, `jvmProfile`): en `UserSettings` del frontend (en `localStorage` como el resto), en `transformUserSettingsForBackend` y en `UserSettings` de Rust como `Option<String>`. Excepción: `lowPowerMode` es solo de frontend y no viaja a Rust.
5. DTOs nuevos hacia el frontend con `#[serde(rename_all = "camelCase")]`. Todo comando nuevo que reciba `modpack_id` llama a `validate_modpack_id`.
6. **Un único helper para ejecutar Java** fuera del juego, `run_java_probe(java: &Path, args: &[String]) -> ProbeResult`, usado en §3.5 y §4.4: `tokio::process::Command` con `creation_flags(0x08000000)` (`CREATE_NO_WINDOW`, para que la build de release no abra una consola), `stdin` nulo, `stdout`/`stderr` capturados, `kill_on_drop(true)` y timeout de 10 s. Siempre con `java`/`java.exe`, nunca `javaw`. Resultado: `Ok`, `Rejected { stderr }` (salió ≠ 0) o `Unavailable { reason }` (timeout, no se pudo lanzar, falta el ejecutable).
7. No se toca `integrity.rs`, auth/OAuth, los 4 archivos de versión, la base de datos ni el servidor. Nada depende del tipo de cuenta: igual con premium y no premium.

### 2.2 Punto único de inserción en el lanzamiento

Dos piezas nuevas en `minecraft.rs`, separando decisión (pura, testeable) y E/S:

```rust
/// Pura: decide qué hacer, sin tocar disco ni red.
pub struct LaunchPlan { pub runtime_dir: Option<PathBuf>, pub jvm_args: Vec<String>, pub queue_temurin: Option<String /*component*/> }
fn plan_launch_tweaks(java: Option<&JavaRequirement>, distribution: &str, temurin_ready: bool,
                      profile: JvmProfile, heap_mb: u32, system_mb: u32, temurin_root: &Path) -> LaunchPlan

/// E/S: lee el JSON, comprueba Temurin, hace la prueba en seco, emite eventos y aplica el plan.
/// Los dos Config son de tipos distintos (Config<()> y Config<Box<dyn Loader>>), ambos implementan Loader.
async fn apply_launch_tweaks<T: Loader>(config: &mut Config<T>, app: &tauri::AppHandle,
                                        settings: &UserSettings, modpack_id: &str, memory_mb: u32) -> LaunchPlan
```

Se llama en las dos ramas **después** de `install()` y **antes** de `launch()` (sobre `let mut config`). Pasos:

1. `required_java(config) -> Option<JavaRequirement { component: String, major: u32 }>`: lee el `VersionMeta` fusionado con el mismo método que Lyceris (`lyceris::util::json::read_json(&config.get_version_json_path())` → `java_version.unwrap_or_default()`), así `component` coincide con el que usará `launch()`. `major` (`i64` en Lyceris) pasa por `u32::try_from`; `major <= 0` o `component` vacío ⇒ `None` (desconocido).
2. Mejora 1: si procede, `config.runtime_dir = Some(temurin_root)` (§3).
3. Mejora 2: `config.custom_java_args = args` si el perfil no es `off` y pasa la prueba en seco (§4.4).
4. Escribe en `launcher.log`: ruta de Java elegida y argumentos de JVM añadidos (sin tokens: los argumentos de juego no se registran).

Reglas de fallback, independientes: si falla la parte de Temurin, se usa Mojang y se mantiene el perfil; si falla el perfil, se usa `off` y se mantiene Temurin. Si `required_java` devuelve `None`, ambas quedan desactivadas: **comportamiento actual**.

### 2.3 Cambios de comportamiento por defecto (excepciones declaradas)

Todo lo nuevo va desactivado salvo estos cambios, que son correcciones o lo que se pide:

| Cambio | Por qué es aceptable |
|--------|----------------------|
| "Copiar" y "Compartir log" censuran más | Es la mejora pedida; antes "Copiar" filtraba datos. Lo copiado sigue siendo lo mismo (las líneas visibles), solo censurado. |
| M1: el log en vivo se actualiza cada 250 ms en vez de por línea | Invisible a efectos prácticos; mismo contenido. |
| M2: con animaciones desactivadas, las animaciones infinitas paran | Es lo que el usuario pidió al desactivarlas. |
| M3: no se refrescan los datos cada 5 min mientras se juega | Se refresca al cerrar el juego. |

---

## 3. Mejora 1 — Java Eclipse Temurin

### 3.1 Qué aporta (honestamente)

Temurin y el runtime de Mojang son el mismo motor (OpenJDK HotSpot). La ganancia real es:

- **Java 8**: Mojang sirve 8u51 (2015) para ≤ 1.16.5; Temurin 8 trae casi 10 años de correcciones de G1, TLS y rendimiento.
- **Java 17/21**: parches de seguridad y de rendimiento más recientes que los del runtime de Mojang.
- Una fuente alternativa si los servidores de Mojang fallan para Java.

Por eso la interfaz dice "Java Eclipse Temurin (más reciente)" y no "optimizado".

### 3.2 Idea clave

Temurin se instala en `meta/java_temurin/<component>/…` con la **misma estructura** que espera Lyceris. `install()` sigue descargando el de Mojang en `java_versions` (fallback siempre disponible y usado por los *processors* de Forge); `apply_launch_tweaks` solo cambia `runtime_dir` si Temurin está listo. Sin fork de Lyceris y sin tocar `parallel_download.rs`.

### 3.3 Flujo

**Clave única: el `component`** (no el major). Un mismo major tiene varios componentes (para 17: `java-runtime-beta`, `java-runtime-gamma`, variantes `*-snapshot`) y Lyceris busca por `component`. Carpeta, marcador, registro de descargas y comandos usan el `component`; el major solo sirve para elegir qué Temurin descargar (§3.4).

1. Ajuste global `javaDistribution: 'mojang' | 'temurin'`, por defecto `mojang`.
2. **Un único disparador de descarga: el lanzamiento.** Al lanzar con `temurin`, `temurin_ready(component)` comprueba el marcador `.lk-temurin.json` y los ejecutables (`bin/java` y `bin/javaw.exe` en Windows; `jre.bundle/Contents/Home/bin/java` en macOS).
   - Listo → se usa Temurin.
   - No listo → se lanza con Mojang **esta vez** y se encola la descarga de ese `component` en segundo plano. **El lanzamiento nunca espera.**
   - Si la descarga falla, se emite `java-runtime-failed { component }` y el frontend muestra el toast una vez por sesión.
3. Una sola descarga por `component` a la vez (registro `Mutex<HashSet<String>>`). Mientras haya descargas, `any_install_running()` devuelve `true`, así `set_data_location` **rechaza** (como ya hace con instalaciones) en vez de mover una carpeta a medias.

### 3.4 Versión según el `majorVersion` que pide Lyceris

| `majorVersion` | Minecraft típico | Temurin |
|----------------|------------------|---------|
| 8 | ≤ 1.16.5 | 8 **solo vanilla, Fabric y Quilt**. Forge con Java 8 → Mojang (riesgo de §3.10). macOS arm64 → Mojang (no existe). |
| 16 | 1.17.x | ninguno → Mojang (16 no es LTS) |
| 17 | 1.18 – 1.20.4 | 17 |
| 21 | 1.20.5 – 1.21.x | 21 |
| 25 | futuras | 25 |
| otro / desconocido | — | ninguno → Mojang |

### 3.5 Descarga, verificación y extracción

- API: `GET https://api.adoptium.net/v3/assets/latest/{major}/hotspot?os={windows|mac|linux}&architecture={x64|aarch64}&image_type=jre&vendor=eclipse`; se usa `binary.package.{link, checksum, size, name}` y `release_name`. Parseo tolerante (`serde(default)`); lista vacía → Mojang.
- **Descarga propia en `java_runtime.rs`** (`utils/downloader.rs` no tiene progreso ni hash en *streaming*): `reqwest` con `redirect::Policy::custom` que solo sigue redirecciones `https` a hosts permitidos (`api.adoptium.net`, `github.com`, `objects.githubusercontent.com`, `release-assets.githubusercontent.com`); SHA256 (`sha2`) calculado mientras se escribe; evento `java-runtime-progress { major, downloaded, total }`.
- El archivo se descarga a `meta/java_temurin/<component>.tmp-<pid>.part`; si supera `size` se corta y se descarta.
- Antes de descargar: `free_disk_bytes ≥ size + 3 × size + 500 MiB` (archivo + extraído + margen). Si no, no descarga.
- Extracción a `meta/java_temurin/<component>.tmp-<pid>/`, se exige **una única carpeta raíz** en el archivo y luego se renombra:
  - Windows `.zip`: `extraction.rs::extract_zip` (no quita la raíz, por eso se extrae a la carpeta temporal y se renombra su única raíz). Usa `enclosed_name` (*zip-slip*).
  - macOS/Linux `.tar.gz`: `flate2` + `tar` (ya en `Cargo.lock`; se añaden como dependencias directas sin crates nuevos), entrada a entrada:
    - Solo se admiten tipos `Regular`, `Directory` y `Symlink`; los *hardlinks* y demás se rechazan.
    - La ruta de cada entrada debe quedar dentro de la raíz (sin `..` que salga, sin rutas absolutas).
    - Los symlinks se crean **al final** y solo si su destino resuelto queda dentro de la raíz (Temurin trae symlinks legítimos con `..` relativos, p. ej. `legal/*`, `libjli.dylib`).
    - Se conservan los permisos de cada entrada (`jspawnhelper` y `bin/*` necesitan el bit de ejecución; Lyceris solo hace `chmod` de `bin/java`).
  - Resultado: Windows/Linux `<component>/bin/java(w)`; macOS: la raíz del tar (`jdk-…-jre/Contents/Home/…`) pasa a ser `<component>/jre.bundle/Contents/Home/…`.
- Comprobación: `run_java_probe(java, ["-version"])` debe devolver `Ok` (código 0). Luego se escribe el marcador, se renombra a `<component>` y se borra el `.part`.
- Al arrancar el launcher se borran `*.tmp-*` y `*.del-*` huérfanos de `java_temurin`.
- Marcador `.lk-temurin.json`: `{ "major": 21, "release": "jdk-21.0.5+11", "sha256": "…", "os": "windows", "arch": "x64", "installedAt": "…" }`.
- Confianza: el checksum llega de la misma API por TLS. Protege de descargas corruptas, no de un compromiso de Adoptium (se documenta; firma GPG queda como mejora futura).

### 3.6 Plataformas, actualizaciones y limpieza

| SO / arquitectura | Con Temurin |
|-------------------|-------------|
| Windows x64, macOS x64, Linux x64 | Sí |
| macOS arm64 | Sí, salvo Java 8 (Mojang, vía Rosetta, como hoy) |
| Windows arm64 | Si la API devuelve paquete aarch64; si no, Mojang |
| Linux arm64 | **Sin cambios garantizados**: los *processors* de Forge y los nativos de LWJGL siguen siendo x64. No se promete nada. |
| Windows x86 / Linux i386 | Mojang (Temurin no se usa) |

- **Actualizaciones en v1: sin botón propio.** Para actualizar: "Borrar" y el siguiente lanzamiento descarga la última. La comprobación automática queda para después.
- Espacio: ~45–55 MB descargados y ~130–160 MB extraídos por versión (8+17+21 ≈ 390–480 MB).
- Comandos nuevos: `get_java_runtime_info() -> { installed: [{ component, major, release, bytes }], downloading: [component] }` y `remove_java_runtimes() -> u64` (bytes liberados). Se ofrece al desactivar la opción.
- Borrado sin carreras con un lanzamiento:
  1. Rechaza con `BUSY` si `any_game_running()`, `minecraft::any_launch_in_progress()` (accesor **nuevo** sobre el `LAUNCHING` privado de `minecraft.rs`) o hay descargas.
  2. Renombra cada `<component>` a `<component>.del-<pid>` (operación atómica: a partir de ahí `temurin_ready` ya no lo ve y un lanzamiento simultáneo usa Mojang).
  3. Borra las carpetas `.del-*` en segundo plano; si el antivirus bloquea algún archivo, se reintenta al arrancar.
- `preflight::damaged_java_runtimes` no se amplía: un Temurin dañado ya lo detecta `temurin_ready` y vuelve a Mojang.
- `get_java_installations_count` y `get_meta_size` no cambian.
- Antivirus que borra `java.exe`: `temurin_ready` falla → Mojang + nueva descarga.

### 3.7 Archivos y comandos

- Nuevo `src-tauri/src/java_runtime.rs` (API, descarga, verificación, extracción, marcador, `required_java`, registro de descargas).
- `meta.rs`: constante `TEMURIN_FOLDER_NAME` y método `MetaDirectories::temurin_dir()`.
- `minecraft.rs`: `plan_launch_tweaks` / `apply_launch_tweaks` (§2.2) y el accesor `any_launch_in_progress()`.
- `launcher.rs`: `any_install_running()` cuenta descargas de Java.
- `main.rs`: `UserSettings.java_distribution`, registrar `get_java_runtime_info` y `remove_java_runtimes`; limpieza de `.tmp-*`/`.del-*` al arrancar.
- `Cargo.toml`: `flate2 = "1"`, `tar = "0.4"`.
- Frontend: `SettingsPage.tsx` (sección Java), `types/launcher.ts`, `launcherService.ts`.

### 3.8 Claves i18n (en / es)

`settings.java` ya existe como texto ("Java") y se reutiliza como título. Las nuevas van bajo `settings.javaRuntime.*`:

| Clave | en | es |
|-------|----|----|
| `settings.javaRuntime.temurin` | `Use Eclipse Temurin Java (newer)` | `Usar Java Eclipse Temurin (más reciente)` |
| `settings.javaRuntime.temurinDesc` | `Downloads Eclipse Temurin and uses it once it is ready. If anything fails, the standard Java is used.` | `Descarga Eclipse Temurin y lo usa cuando está listo. Si algo falla, se usa el Java estándar.` |
| `settings.javaRuntime.downloading` | `Downloading Java {{major}}: {{percent}}%` | `Descargando Java {{major}}: {{percent}} %` |
| `settings.javaRuntime.installed` | `Installed: {{list}}` | `Instalado: {{list}}` |
| `settings.javaRuntime.remove` | `Delete Temurin ({{size}} MB)` | `Borrar Temurin ({{size}} MB)` |
| `settings.javaRuntime.removeConfirm` | `Delete the downloaded Temurin Java? The standard Java will be used.` | `¿Borrar el Java Temurin descargado? Se usará el Java estándar.` |
| `settings.javaRuntime.busy` | `Close the game and wait for downloads to finish first.` | `Cierra el juego y espera a que terminen las descargas.` |
| `settings.javaRuntime.failed` | `Temurin could not be downloaded. The standard Java will be used.` | `No se pudo descargar Temurin. Se usará el Java estándar.` |

El aviso `failed` se muestra una vez por sesión del launcher, como toast.

### 3.9 GraalVM: fuera de la v1

- Oracle GraalVM usa la licencia GFTC: descargarlo automáticamente requiere revisión legal.
- GraalVM CE no cubre todas las versiones y no tiene Java 8.
- La ganancia en Minecraft depende de flags propios y RAM extra.
- Ampliarlo después: nuevo valor de `javaDistribution` y rama propia en `java_runtime.rs` y en los perfiles.

### 3.10 Riesgos

| Riesgo | Mitigación |
|--------|------------|
| `component` distinto del descargado | Todo usa el `component` que lee `required_java` del mismo JSON que Lyceris; antes de cambiar `runtime_dir` se comprueba el ejecutable. |
| Forge antiguo con Java 8 moderno | Las comprobaciones de firma de JAR de 8u321+ dan `NoSuchMethodError … ManifestEntryVerifier` en Forge 1.13–1.16.5 antiguos (**a verificar** en el changelog de Forge; corregido hacia 36.2.26). Por eso Forge + Java 8 se queda en Mojang (§3.4); la prueba `-version` no lo detectaría. |
| Un modpack falla con Temurin | Desactivar la opción vuelve a Mojang en el siguiente lanzamiento. Opción por instancia: pregunta abierta (§9). |
| Cambio de la API de Adoptium | Parseo tolerante, cualquier error → Mojang; test `#[ignore]` real. |
| Carrera con `set_data_location` o "Borrar" | Registro de descargas + `any_install_running()`. |
| La descarga en segundo plano compite con la carga del juego | Ancho de banda moderado; se acepta (solo la primera vez). |

### 3.11 Criterios de aceptación y tests

Aceptación: con la opción activada, el segundo lanzamiento usa Temurin (`launcher.log`), el primero no esperó, y con cualquier fallo de red o checksum el juego arranca con Mojang.

- `cargo test java_runtime` (fixtures con `include_str!` dentro de `mod tests`; el crate es solo binario):
  - URL por SO / arquitectura / versión; tabla `major → Temurin`.
  - Parseo de una respuesta de la API guardada.
  - SHA256 válido / inválido.
  - Extracción de un `.zip` y un `.tar.gz` mínimos creados en el test: carpeta raíz quitada, `..` rechazado, estructura macOS.
  - Tar con symlink que escapa de la raíz → rechazado; symlink relativo legítimo → creado; hardlink → rechazado; bit de ejecución conservado (Unix).
  - `temurin_ready`: sin marcador / sin `java` / sin `javaw.exe` / listo.
  - Tabla `component → major → Temurin`, incluido Forge + 8 → Mojang.
  - `plan_launch_tweaks`: tabla de casos (distribución × listo/no listo × requisito desconocido).
  - Borrado: tras renombrar a `.del-*`, `temurin_ready` devuelve `false`.
  - Política de redirecciones: host no permitido rechazado (y registrado en el log).
- `cargo test -- --ignored temurin_real`: descarga real de Temurin 8, 17 y 21 a la caché fija `src-tauri/target/temurin-test-cache` (reutilizable entre ejecuciones e independiente de otros tests) y `run_java_probe(["-version"])` debe dar `Ok`. Se ejecuta por consola, sin modpacks.
- Manual en build real: activar, lanzar dos veces, ver la ruta de Java en `launcher.log`.

---

## 4. Mejora 2 — Perfiles de JVM

### 4.1 Perfiles

Función pura nueva en `src-tauri/src/jvm_flags.rs`:

```rust
pub enum JvmProfile { Off, Low, Balanced, High }
pub fn profile_args(profile: JvmProfile, java_major: u32, heap_mb: u32, system_mb: u32) -> Vec<String>
```

`Off` (por defecto) → vector vacío: lanzamiento idéntico al actual.

Base G1 (`G1`): `-XX:+UseG1GC -XX:+ParallelRefProcEnabled -XX:MaxGCPauseMillis=200 -XX:+UnlockExperimentalVMOptions -XX:+DisableExplicitGC -XX:G1NewSizePercent=30 -XX:G1MaxNewSizePercent=40 -XX:G1HeapRegionSize=8M -XX:G1ReservePercent=20 -XX:G1HeapWastePercent=5 -XX:G1MixedGCCountTarget=4 -XX:InitiatingHeapOccupancyPercent=15 -XX:G1MixedGCLiveThresholdPercent=90 -XX:SurvivorRatio=32 -XX:+PerfDisableSharedMem -XX:MaxTenuringThreshold=1` (flags de Aikar adaptados).

```text
pref = ["-XX:+IgnoreUnrecognizedVMOptions"]

Low:      pref + [-XX:+UseG1GC, -XX:MaxGCPauseMillis=100, -XX:+ParallelRefProcEnabled,
                  -XX:+DisableExplicitGC, -XX:+UseStringDeduplication]
Balanced: pref + G1
High:
  pretouch = heap_mb <= system_mb / 2
  if java_major >= 21 && heap_mb >= 8192 && system_mb >= 15000:
      args = pref + [-XX:+UseZGC]
      if java_major in 21..=22: args += [-XX:+ZGenerational]
  else:
      args = pref + G1
  if pretouch: args += [-XX:+AlwaysPreTouch, -Xms{heap_mb}M]
```

Notas técnicas:

- `-XX:+IgnoreUnrecognizedVMOptions` evita que un **nombre** de flag desconocido impida arrancar. En JDK 9+ **no** cubre flags experimentales sin `UnlockExperimentalVMOptions` (que va antes que ellos) ni valores mal formados. Por eso los valores están fijados en el código y probados (§4.7).
- `ZGenerational`: necesario en 21–22; en 23+ es el modo por defecto y el flag solo genera un aviso.
- El umbral de 15000 MiB incluye los equipos de "16 GB" (que reportan ~15,8 GiB).
- Java 8 usa siempre G1 (ZGC no existe ahí: lo cubre `java_major >= 21`).
- Los perfiles no cambian `-Xmx`: la RAM sigue mandando como hoy.

### 4.2 Dónde se guarda y cómo se elige

- Global: `UserSettings.jvmProfile?: 'off' | 'low' | 'balanced' | 'high'` y en Rust `jvm_profile: Option<String>`.
- Por instancia, igual que la RAM: `InstanceMetadata.jvm_profile: Option<String>` (`"global"` o un perfil), con `rename = "jvmProfile"`.
- Prioridad: instancia (si no es `global`) > global > `off`. Valor desconocido → `off`.
- Comando nuevo `update_instance_jvm_settings(modpack_id: String, jvm_profile: Option<String>) -> ()` (con `validate_modpack_id`; perfil desconocido → error `INVALID_PROFILE`). `update_instance_ram_settings` no cambia.
- UI: selector en Ajustes (global) y en `ProfileOptionsModal.tsx` (por instancia, con opción "Usar el ajuste global").

### 4.3 Integración

En `apply_launch_tweaks` (§2.2): `java_major` de `required_java` (si no se sabe → `off`), `system_mb` con el mismo código que `get_system_memory`, y `config.custom_java_args = profile_args(…)`.

### 4.4 Prueba en seco y fallback

La JVM escribe sus errores de arranque en stderr (va a `launcher.log`) y en Windows `javaw` puede abrir un diálogo; por eso no se depende de detectar el fallo después.

1. Antes de lanzar con un perfil distinto de `off`: `run_java_probe(java, ["-Xmx<heap>M", <profile_args sin -Xms ni AlwaysPreTouch>, "-version"])` (§2.1.6). El vector es exactamente el que se usará al lanzar, salvo esos dos (que reservarían toda la RAM).
2. Clasificación del resultado:
   - `Ok` → se lanza con el perfil.
   - `Rejected` **y** el stderr contiene `Unrecognized VM option`, `Improperly specified VM option`, `Multiple garbage collectors`, `is experimental` o `Could not create the Java Virtual Machine` → **perfil incompatible**.
   - Cualquier otro `Rejected` o `Unavailable` (timeout, no se pudo lanzar) → **no se culpa al perfil**: se registra en `launcher.log` y se lanza con `off` esa vez, sin aviso.
3. Solo los resultados `Ok` y "perfil incompatible" se guardan en caché en memoria por `hash(ruta de java + args)`: se paga una vez por sesión y combinación (~0,3–1 s). Un fallo transitorio no se guarda.
4. Si el perfil es incompatible: se lanza esa vez con `off`, el stderr va a `launcher.log` y se emite `jvm-profile-fallback-<id>` con payload `{ stderr: string[] }` (máx. 5 líneas, ya pasadas por `redact`).
5. Frontend: en `LauncherContext.tsx`, junto a los listeners de `startEvent`/`exitEvent` del lanzamiento, un listener de `jvm-profile-fallback-<id>` que llama a `setKnownErrorDialog` con el error conocido `crash_jvm_args` (entrada nueva en `knownErrors.ts` → `LOCAL_FALLBACK`, patrón `^crash_cause:jvm_args$`) y las líneas como detalle. Se muestra **una vez por sesión y modpack**; los siguientes lanzamientos con el mismo resultado en caché solo lo registran.
6. No se cambia el perfil guardado automáticamente: lo decide el jugador. (Un botón de acción en `KnownErrorModal` queda como pregunta abierta, §9.)

### 4.5 Claves i18n (en / es)

| Clave | en | es |
|-------|----|----|
| `settings.jvmProfile.title` | `Java performance profile` | `Perfil de rendimiento de Java` |
| `settings.jvmProfile.desc` | `Extra Java arguments tuned for Minecraft. "Off" launches exactly as before.` | `Argumentos de Java ajustados para Minecraft. "Desactivado" lanza igual que antes.` |
| `settings.jvmProfile.off` | `Off` | `Desactivado` |
| `settings.jvmProfile.low` | `Low (older PCs)` | `Bajo (PCs antiguos)` |
| `settings.jvmProfile.balanced` | `Balanced (recommended)` | `Equilibrado (recomendado)` |
| `settings.jvmProfile.high` | `High (16 GB RAM or more)` | `Alto (16 GB de RAM o más)` |
| `settings.jvmProfile.global` | `Use global setting` | `Usar el ajuste global` |

`crash_jvm_args` lleva su texto en `knownErrors.ts` (como las demás causas), en en y es.

### 4.6 Argumentos libres del usuario: fuera de la v1

La revisión mostró que una lista de rechazados no basta: `-Dfabric.addMods=`, `-DlegacyClassPath=`, `-Xrunjdwp`, `-XX:OnError=`, `-XX:VMOptionsFile=`, `@argfiles`, `-Djava.library.path=`… cargan código o ejecutan comandos, y Lyceris sustituye `${auth_access_token}` dentro de los argumentos (expondría el token a cualquier mod). Si se hace más adelante, requisitos mínimos:

- Lista de **permitidos** exacta (`-Xms/-Xmx/-Xmn/-Xss` numéricos y una lista cerrada de `-XX:`), validada **en Rust al lanzar**, no solo en la interfaz.
- Rechazar todo lo que contenga `${` o empiece por `@`.
- Desactivado en modpacks oficiales y de partner.
- Un test negativo por cada vía conocida.
- No es un anticheat: solo protege de errores del usuario.

### 4.7 Riesgos

| Riesgo | Mitigación |
|--------|------------|
| Un argumento rompe el arranque con una versión de Java | Prueba en seco (§4.4) + test por consola con Java 8/17/21 reales + `off` por defecto. |
| `AlwaysPreTouch` + `-Xms` en un PC justo de RAM | Solo en **Alto** y si `heap ≤ system/2`. |
| ZGC consume más RAM | Solo con heap ≥ 8 GB y equipo ≥ 15000 MiB. |
| Se pierde el perfil al reparar/actualizar | §2.1.3 + test de regresión. |

### 4.8 Criterios de aceptación y tests

Aceptación: con `off`, el comando de lanzamiento es idéntico al actual; con cada perfil, la prueba en seco pasa en Java 8, 17 y 21 y `launcher.log` muestra los argumentos.

- `cargo test jvm_flags`: tabla perfil × Java 8/17/21/23/25 × RAM con el vector exacto; `off` ⇒ vacío; un solo `Use*GC`; `ZGenerational` solo en 21–22; `UnlockExperimentalVMOptions` antes de los experimentales; `AlwaysPreTouch` solo con `heap ≤ system/2`.
- `cargo test`: `required_java` con JSON fusionados de muestra (vanilla 1.12.2 → 8, 1.20.1 Forge → 17, 1.21 NeoForge → 21, JSON sin `javaVersion` → valor por defecto de Lyceris).
- `cargo test`: `InstanceMetadata` antiguo se lee y se guarda sin campos nuevos; `carry_over_user_fields` conserva `jvm_profile` (función pura, sin red).
- `cargo test`: clasificación de `run_java_probe` con stderr de ejemplo (incompatible / transitorio / ok) y que los transitorios no entran en caché.
- `cargo test -- --ignored jvm_flags_real`: descarga por su cuenta (o reutiliza) la caché fija `src-tauri/target/temurin-test-cache` y, si existen, usa también los runtimes de Mojang de `meta/java_versions/*` del equipo (8u51, 17, 21). Para cada perfil y Java ejecuta la misma prueba en seco y exige `Ok`. No depende del orden de otros tests ni de tener modpacks.
- `vitest`: `knownErrors` reconoce `crash_cause:jvm_args`; el listener de `jvm-profile-fallback-<id>` abre el diálogo una sola vez (mock de `listen`).

---

## 5. Mejora 3 — Copiar / subir el log censurado

### 5.1 Objetivo

Ningún camino que **saque** el log del equipo (copiar o subir) lo hace sin censurar, y la censura ocurre **siempre en Rust**. "Descargar" sigue guardando el archivo en bruto (no sale del equipo).

### 5.2 Qué se oculta y qué no

Se oculta: tokens de Minecraft (JWT), `--accessToken`/`--xuid`/`--clientId`, `Session ID is token:…`, tokens de Microsoft/MSA, cabeceras `Bearer`/`XBL3.0`, pares `*token=…`, correos, IPv4/IPv6 y carpetas de usuario del SO.

No se oculta (soporte lo necesita y es público): nombre de Minecraft, UUID del jugador, nombres de host de servidores, versiones de mods.

### 5.3 Reglas

Compiladas una vez (`once_cell::Lazy`), aplicadas en este orden (específicas primero). `(?i)` solo donde se indica. En las reglas de valor, `V` = `[^\s"',;\[]+` (el valor **no puede empezar por `[`**, así un marcador ya puesto no vuelve a casar y no se cuenta dos veces).

| # | Regla | Regex (literal de Rust `r"…"`) | Reemplazo | Contador |
|---|-------|--------------------------------|-----------|----------|
| 1 | Carpeta de usuario de este equipo | `redact_home` actual, sensible a mayúsculas (sin cambios) | `~` | `paths` |
| 2a | Rutas de usuario Windows | `(?i)\b([a-z]:(?:\\\\\|\\\|/)users(?:\\\\\|\\\|/))([^\\/\r\n"'<>\|]+)` | `${1}[REDACTED_USER]` | `paths` |
| 2b | Rutas de usuario Unix/macOS | `(/(?:home\|Users)/)([^/\s"']+)` | `${1}[REDACTED_USER]` | `paths` |
| 3 | Argumentos con valor | `(?i)(--(?:accessToken\|xuid\|clientId\|session))(\s+)[^\s\[]\S*` | `${1}${2}[REDACTED_TOKEN]` | `tokens` |
| 4 | Sesión legacy | `\btoken:[^:\s\[]+:[0-9a-fA-F-]+` | `token:[REDACTED_TOKEN]` | `tokens` |
| 5 | Clave = valor | `(?i)\b((?:access\|refresh\|id\|session\|auth\|xsts\|user)[_-]?token["']?\s*[:=]\s*["']?)[^\s"',;\[]+` | `${1}[REDACTED_TOKEN]` | `tokens` |
| 6a | `Bearer` | `(?i)\b(Bearer\s+)[^\s\[]\S*` | `${1}[REDACTED_TOKEN]` | `tokens` |
| 6b | `XBL3.0` | `XBL3\.0 x=[^;\s]+;[^\s"',]+` | `XBL3.0 x=[REDACTED_TOKEN]` | `tokens` |
| 7 | JWT | `\beyJ[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}\.[A-Za-z0-9_-]{10,}` | `[REDACTED_TOKEN]` | `tokens` |
| 8 | Tokens MSA (sensible a mayúsculas, para no casar base64 de skins) | `\bM\.[CR]\d+_[A-Za-z0-9!*$._-]{20,}` y `\bEw[A-Za-z0-9+/]{100,}={0,2}` | `[REDACTED_TOKEN]` | `tokens` |
| 9 | Correo | `(?i)\b[a-z0-9._%+-]+@[a-z0-9-]+(?:\.[a-z0-9-]+)*\.[a-z]{2,}\b` (TLD alfabético: no casa `modid@1.2.3`) | `[REDACTED_EMAIL]` | `emails` |
| 10 | IPv4 | `(\d{1,3})\.(\d{1,3})\.(\d{1,3})\.(\d{1,3})` + validación en código: cada octeto ≤ 255; el carácter anterior no es `[\w.-]`; el siguiente no es `[\w-]` ni un `.` seguido de dígito (así `1.2.3.4.` al final de frase sí se oculta); se respetan `127.0.0.1` y `0.0.0.0` | `[REDACTED_IP]` | `ips` |
| 11 | IPv6 | `(?i)(?:[0-9a-f]{1,4}:){7}[0-9a-f]{1,4}` y `(?i)(?:[0-9a-f]{1,4}:){1,6}:(?:[0-9a-f]{1,4}(?::[0-9a-f]{1,4}){0,5})?` + validación en código: no precedida/seguida de `[\w:]`, al menos 2 grupos hex, y se respeta `::1`. Así no casa horas `12:34:56` (no tienen `::` ni 7 `:`) ni `this::add` (`this` no es hex) | `[REDACTED_IP]` | `ips` |

- El crate `regex` no tiene *lookaround*: los límites de las reglas 10 y 11 se comprueban en código sobre cada coincidencia (`captures_iter` + mirar los bytes vecinos).
- **Regla 10, cambio tras probar con un log real de Forge:** las versiones de mods de cuatro números (`lootr 1.2.3.4`, `Current: 1.2.3.4 Target: …`) se ocultaban como IPs. Ahora una IPv4 solo se oculta si va en forma de socket (`/1.2.3.4` o `1.2.3.4:puerto`) o si la línea tiene una palabra de red (`connect…`, `address`, `ip`, `host`, `lan`, `peer`, `proxy`, `netty`, `joined`…). mclo.gs vuelve a ocultar IPs por su cuenta al subir.
- Idempotencia: `redact(redact(x))` da el mismo texto **y** contadores a cero, porque ningún valor puede empezar por `[` y los marcadores no casan con las demás reglas.
- `regex = "1"` pasa a dependencia **directa** en `Cargo.toml` (ya está en `Cargo.lock` 1.13.2, sin crates nuevos).

### 5.4 API en Rust (ampliando `share_log.rs`)

```rust
#[derive(Serialize, Default)] #[serde(rename_all = "camelCase")]
pub struct RedactionCounts { pub tokens: u32, pub ips: u32, pub emails: u32, pub paths: u32 }
/// `home`: carpeta de usuario del SO (dirs::home_dir()); None en los tests que no la usan.
pub fn redact(text: &str, home: Option<&str>) -> (String, RedactionCounts)
```

El nombre de usuario del PC queda oculto porque forma parte de la carpeta de usuario (reglas 1 y 2); no hay una regla aparte para el nombre suelto.

- `redact_home` y sus tests se conservan; es la regla 1.
- Orden fijo siempre: `redact` → `fit_to_limits`.

### 5.5 Comandos Tauri

| Comando | Estado | Qué hace |
|---------|--------|----------|
| `share_instance_log(modpack_id) -> String` | Existente, **misma firma** | Usa `redact` en lugar de `redact_home`. |
| `preview_shared_log(modpack_id: String) -> SharePreviewDto` | **Nuevo** | `{ counts, previewLines: Vec<String> (últimas 300, censuradas), truncated: bool }`. Error `LOG_NOT_FOUND` igual que `share_instance_log`. Llama a `validate_modpack_id`. |
| `redact_log_text(text: String) -> RedactedTextDto` | **Nuevo** | `{ text, counts }`. Para "Copiar". Si la entrada pasa de 1 MiB, se queda con el final (corte en límite de carácter) en vez de fallar. |

### 5.6 Coherencia entre vista previa y subida

Sin caché: `redact` es determinista, así que vista previa y subida coinciden mientras `latest.log` no cambie. Si el juego sigue escribiendo entre ambas, la subida incluye esas líneas nuevas, también censuradas. Lo que se sube es siempre texto censurado por Rust a partir del archivo, nunca texto venido del frontend. (La v2 proponía una caché; se quitó: no garantizaba más coherencia y solo ahorraba < 300 ms.)

### 5.7 Frontend

- `LogsSection.tsx`, "Copiar": `invoke('redact_log_text', { text: logs.join('\n') })` y copia `text`. Mismo contenido que hoy (las líneas visibles), censurado. Si `invoke` falla, **no se copia nada** y se muestra `modpacks.logsCopyFailed` (existente): nunca se cae a copiar sin censurar.
- `ShareLogButton.tsx`, paso "confirm": pide `preview_shared_log`, muestra el resumen y un botón "Ver qué se envía" que despliega las 300 líneas en un panel de solo lectura. En `KnownErrorModal` funciona igual (lee el archivo; no depende de líneas en memoria). Si no hay log: `shareLog.noLog` (existente).
- Mocks de `navigator.clipboard` en los tests de vitest.

### 5.8 Claves i18n (en / es)

Plurales con el formato que entiende i18next v26 (`_one` / `_other`); la lista se une con `Intl.ListFormat` en el idioma activo.

| Clave | en | es |
|-------|----|----|
| `shareLog.confirmTextRedacted` | `Your log will be uploaded to mclo.gs, a public site. Anyone with the link can see it. Tokens, IP addresses, emails and your PC user name are hidden first.` | `Tu log se subirá a mclo.gs, una web pública. Cualquiera con el enlace puede verlo. Antes se ocultan tokens, IPs, correos y el nombre de usuario de tu PC.` |
| `shareLog.hiddenSummary` | `Hidden: {{list}}` | `Ocultado: {{list}}` |
| `shareLog.count.tokens_one` / `_other` | `{{count}} token` / `{{count}} tokens` | `{{count}} token` / `{{count}} tokens` |
| `shareLog.count.ips_one` / `_other` | `{{count}} IP` / `{{count}} IPs` | `{{count}} IP` / `{{count}} IPs` |
| `shareLog.count.emails_one` / `_other` | `{{count}} email` / `{{count}} emails` | `{{count}} correo` / `{{count}} correos` |
| `shareLog.count.paths_one` / `_other` | `{{count}} user path` / `{{count}} user paths` | `{{count}} ruta de usuario` / `{{count}} rutas de usuario` |
| `shareLog.nothingHidden` | `No tokens, IPs or emails were found.` | `No se han encontrado tokens, IPs ni correos.` |
| `shareLog.preview` | `See what will be sent` | `Ver qué se envía` |
| `shareLog.previewTitle` | `Last 300 lines, as they will be sent` | `Últimas 300 líneas, tal como se enviarán` |
| `shareLog.truncated` | `The log is long: only the start and the end will be sent.` | `El log es largo: solo se enviarán el principio y el final.` |
| `modpacks.logsCopiedHidden` | `Log copied. Hidden: {{list}}` | `Log copiado. Ocultado: {{list}}` |

`shareLog.confirmText` no se borra ni se cambia (por la regla de no tocar claves); deja de usarse.

### 5.9 Riesgos

| Riesgo | Mitigación |
|--------|------------|
| Falsos positivos (versiones como IPv4) | Aceptado: ocultar de más es preferible; tests con nombres reales de mods. |
| Formato de token nuevo no reconocido | Reglas genéricas (clave=valor, JWT, `Bearer`); se amplían con tests. |
| Rendimiento con logs de 9 MiB | Objetivo < 300 ms en `--release`; test `#[ignore]` de rendimiento. |

### 5.10 Criterios de aceptación y tests

Aceptación: ni "Copiar" ni "Compartir log" dejan salir ninguno de los ejemplos de la tabla de tests; el resumen coincide con lo ocultado.

- `cargo test share_log`: un test positivo por fila (incluidas rutas con espacios, `\\`, `%20`, mayúsculas; IPv4 al final de frase `… 1.2.3.4.`; `XBL3.0 x=uhs;tok`) y negativos: `1.20.1`, `forge-47.2.0`, `[12:34:56]`, `this::add`, base64 de skin, UUID de jugador, `127.0.0.1`, `::1`, `play.servidor.com`, `modid@1.2.3`. Idempotencia de texto **y** contadores a cero en la segunda pasada; recuentos. Fixture `latest.log` inventado cargado con `include_str!`.
- `vitest`: `ShareLogButton` muestra el resumen con plurales (mock de `invoke`); "Copiar" en `LogsSection` llama a `redact_log_text` y, si falla, no escribe en el portapapeles (mock de `navigator.clipboard`).
- Manual en build real: copiar y compartir el log de una sesión real con cuenta premium y no premium.

---

## 6. Mejora 4 — Menor consumo de la interfaz

### 6.1 Hallazgos

| # | Dónde | Qué pasa | Impacto |
|---|-------|----------|---------|
| H1 | `ModpackDetailsRefactored.tsx` (listener `minecraft-log-<id>`) | Por cada línea: copia del array de 500, nuevo `filter` en `LogsSection`, re-render de 500 filas (`key={idx}`) y `scrollTop`; el contador de la pestaña re-renderiza aunque no esté abierta. El juego escribe cientos de líneas/s al cargar. | Alto mientras carga con la ficha abierta |
| H2 | `LauncherContext.tsx` | `contextValue` sin `useMemo`: los 14 consumidores re-renderizan en cada `dispatch`. `useMemo` no bastaría porque `modpackStates` cambia en cada evento de progreso. | Medio durante instalaciones (a medir) |
| H3 | `LauncherContext.tsx:460-473` | `refreshData` cada 5 min sigue mientras se juega. | Bajo |
| H4 | `AnimationContext.tsx` | Con animaciones desactivadas, las infinitas siguen (falta `iteration-count`). | Medio |
| H5 | `ModpackCard.tsx`, `ModpackActions.tsx` | Progreso falso con `setInterval` de 50 ms durante ~2,5 s. | Bajo |
| H6 | 22 `<img>`, 2 con `loading="lazy"` | Se decodifican todos los logos al entrar. | Bajo-medio |
| H7 | 26 `backdrop-blur`, algunos siempre visibles (p. ej. `OfflineBanner.tsx`) | Coste de GPU continuo donde es visible. | Bajo-medio |
| H8 | `main.rs::get_system_memory` | `System::new_all()` enumera todos los procesos; se llama en Ajustes, opciones de perfil y al lanzar. | Bajo |

### 6.2 Medidas

Correcciones (para todos):

- **M1 (H1)** Hook nuevo `useBatchedLogs(max = 500, intervalMs = 250) → { logs, push, clear }`: acumula en un `useRef` y vuelca al estado cada 250 ms; `clear` en `minecraft-started`; vacía el búfer al desmontar. Mismo evento y mismo límite. (Agrupar en Rust con un evento por lotes queda como siguiente paso: requeriría un evento nuevo.)
- **M2 (H4)** Solo CSS: añadir `animation-iteration-count: 1 !important` al estilo que inyecta `AnimationContext`. `prefers-reduced-motion` ya lo cubre `App.css`; no se toca la lógica JS.
- **M3 (H3)** Función pura `shouldRunPeriodicRefresh(playingCount, visibilityState)` evaluada en cada tic con `playingCountRef.current` y `document.visibilityState`; si no toca, se salta. Al cerrar el juego se lanza un `refreshData`. `updateActiveStatus` y `updateService` no se tocan.
- **M4 (H6)** `loading="lazy" decoding="async"` en logos de tarjeta y capturas.
- **M5 (H8)** `System::new()` + `refresh_memory()`: misma firma, mismo valor.

Modo **"bajo consumo"** (ajuste `lowPowerMode`, en `localStorage` como los demás, por defecto `false`; solo frontend):

- Fuerza animaciones desactivadas (reutiliza `AnimationContext`).
- Clase `low-power` en `<html>`: `.low-power * { backdrop-filter: none !important; }`.
- Texto de ayuda que sugiere activar "Ocultar en la bandeja al jugar" (no lo cambia solo).

Solo si las mediciones lo justifican (no en el primer PR): **M6** limitar `dispatch` de progreso a uno cada 100 ms; **M7** sustituir el progreso falso por una transición CSS.

### 6.3 Medición (antes y después)

1. **Administrador de tareas** (build de release, Windows): CPU y memoria de `luminakraft-launcher.exe` + sus `msedgewebview2.exe`; 60 s, 3 repeticiones, media:
   - A. Reposo en la página de modpacks.
   - B. Juego cargando un modpack grande con la ficha abierta en la pestaña de logs.
   - C. Jugando, launcher visible.
2. **Sin modpacks (dev)**: el criterio de aceptación de M1 es un test de `vitest` con *fake timers*: 1 000 `push` en 1 s producen ≤ 4 actualizaciones de estado. (Un generador de logs sintéticos para el Profiler no sirve aquí: la ficha del modpack no se puede abrir sin `.env.local`; se descarta.)
3. Criterio: en B la CPU del launcher baja ≥ 50 % (build real); el test de `useBatchedLogs` pasa; A y C no empeoran.

### 6.4 Archivos, comandos e i18n

- Archivos: `ModpackDetailsRefactored.tsx`, nuevo `src/hooks/useBatchedLogs.ts`, `AnimationContext.tsx`, `LauncherContext.tsx` (solo el refresco periódico), `ModpackCard.tsx`, `ModpackActions.tsx` (solo si M7), `ModpackScreenshotGallery.tsx`, `SettingsPage.tsx`, `App.css`, `types/launcher.ts`, `main.rs` (`get_system_memory`).
- Comandos nuevos: ninguno.
- i18n:

| Clave | en | es |
|-------|----|----|
| `settings.lowPowerMode` | `Low power mode` | `Modo bajo consumo` |
| `settings.lowPowerModeDesc` | `Turns off animations and blur effects to use less CPU and GPU. Tip: also enable "hide to tray while playing".` | `Desactiva animaciones y desenfoques para gastar menos CPU y GPU. Consejo: activa también "ocultar en la bandeja al jugar".` |

### 6.5 Riesgos

- Retraso de hasta 250 ms en el log en vivo: aceptado.
- Datos algo más viejos tras jugar: se refrescan al cerrar el juego.

### 6.6 Criterios de aceptación y tests

Aceptación: los criterios de §6.3 y ninguna diferencia visible salvo las declaradas en §2.3.

- `vitest` (con *fake timers*): `useBatchedLogs` agrupa, respeta 500, `clear` vacía, limpia el temporizador al desmontar; `shouldRunPeriodicRefresh` (tabla); el CSS inyectado incluye `iteration-count`. `matchMedia` mockeado donde haga falta; `AnimationProvider` envuelto con un `LauncherContext` de prueba.
- Medición manual en build real (A/B/C).

---

## 7. Orden de implementación

Un PR por mejora; dentro de cada uno, un commit por cambio lógico (Conventional Commits, sin atribución).

| Paso | Contenido | Por qué |
|------|-----------|---------|
| 1 | **Mejora 3**: reglas + tests → `redact_log_text` → "Copiar" → `preview_shared_log` → resumen y vista previa | Cierra una fuga real; aislado. |
| 2 | **Mejora 4**: medir → M1, M2, M5, M4 → M3 → medir → modo bajo consumo | Correcciones locales; medir antes evita trabajo inútil. |
| 3 | **Mejora 2**: `required_java` + `apply_launch_tweaks` (sin efectos) → `jvm_flags` + tests → ajustes y comando → prueba en seco + `crash_jvm_args` | `required_java` y `apply_launch_tweaks` los reutiliza la mejora 1. |
| 4 | **Mejora 1**: `java_runtime` (API, descarga, extracción) + tests → `temurin_ready` en `apply_launch_tweaks` → descarga en segundo plano → Ajustes → borrar | La más grande. |

Tras cada paso se repiten las comprobaciones de §8.

---

## 8. Verificación

Referencia tomada antes de cualquier cambio (2026-11-30, `main` limpio):

| Comando | Resultado |
|---------|-----------|
| `npm run lint` | OK, 0 avisos |
| `npm run test` | 9 archivos, 64 tests OK |
| `cargo check` | OK |
| `cargo clippy -- -D warnings` | **Ya falla: 47 errores previos** (no se arreglan aquí) |
| `cargo test` | 48 OK, 0 fallos, 4 ignorados |

Criterio "sin regresiones": lint y vitest sin fallos nuevos; `cargo test` verde con los tests nuevos; clippy: la lista ordenada de errores no crece y ningún archivo o función nueva aporta errores.

Lo que **no** se puede probar en dev (sin `.env.local` no se cargan modpacks ni se lanza el juego) y hay que probar a mano en una build real:

1. Lanzar un modpack con cada perfil en Java 17 y 21 (y uno de Java 8); ver en `launcher.log` los argumentos y que arranca.
2. Activar Temurin, lanzar dos veces, ver en `launcher.log` que el segundo usa `java_temurin` y que el primero no esperó.
3. Copiar y compartir el log de una sesión real, con cuenta premium y no premium.
4. Medir CPU/RAM (§6.3 A/B/C).
5. macOS arm64 y Linux, si hay máquina: Temurin y permisos de ejecución.

Lo que **sí** se prueba sin modpacks: todos los `cargo test`, los `#[ignore]` reales por consola (`temurin_real`, `jvm_flags_real`, con red) y vitest.

---

## 9. Reversión y preguntas abiertas

### 9.1 Reversión

- Mejoras 1 y 2: desactivar la opción / poner el perfil en `off` devuelve el comportamiento actual en el siguiente lanzamiento, sin reinstalar. Los campos nuevos en disco se ignoran si se vuelve a una versión anterior del launcher.
- Mejora 3: revertir el PR; no deja datos en disco.
- Mejora 4: revertir el PR; `lowPowerMode` queda en `localStorage` sin efecto.

### 9.2 Preguntas abiertas

1. ¿Temurin también por instancia (para un modpack concreto que falle), o basta global en la v1?
2. ¿Botón "Volver a Desactivado" dentro del error `crash_jvm_args` (requiere ampliar `KnownErrorModal` con acciones), o basta el texto?
3. ¿Se quiere en algún momento la vía de argumentos libres con lista de permitidos (§4.6)?
4. ¿Censurar también `launcher.log` cuando se entrega a soporte (§1.5)?
5. `carry_over_user_fields` (§2.1.3): ¿conservar también `ram_allocation`/`custom_ram` al reparar o actualizar? Hoy se pierden; cambiarlo es un cambio de comportamiento.
6. Forge con Java 8 se queda en Mojang (§3.4). ¿Se quiere comprobar la versión exacta de Forge para permitir Temurin 8 en Forge 1.16.5 ≥ 36.2.26?

---

## 10. Revisión EGM: qué se aplicó y qué no

Informe completo: carpeta de notas de la sesión, `egm-review-1.md`.

| Hallazgo | Decisión |
|----------|----------|
| B1 argumentos libres permiten saltarse integridad y exponer el token | **Aplicado**: fuera de la v1, requisitos en §4.6. |
| B2 `settings.java` ya existe | **Aplicado**: `settings.javaRuntime.*`. |
| I1 detección de fallo de JVM con premisa falsa | **Aplicado**: prueba en seco (§4.4). |
| I2 `crash_cause` vive en `knownErrors.ts` | **Aplicado**. |
| I3 "Copiar" cambiaba de comportamiento; vista previa ≠ subida | **Aplicado**: `redact_log_text` (§5.5); la caché de la v2 se quitó en la segunda pasada. |
| I4 API de `redact` incoherente | **Aplicado**: tabla de reglas (§5.3). |
| I5 huecos y falsos positivos | **Aplicado**. "IPv4 solo con contexto de red" se descartó al principio, pero **se aplicó después** al probar con un log real (ocultaba 8 versiones de mods y ninguna IP). "Sustituir primero los secretos reales" **descartado**: el token sí llega a Rust en `UserSettings` al lanzar, pero `share_instance_log` no recibe ajustes; pasárselo cambiaría su firma o mandaría el token por IPC solo para esto. Las reglas genéricas (JWT, `--accessToken`) ya cubren el token de Minecraft. |
| I6 `required_java` debe leer el JSON fusionado | **Aplicado** (§2.2). |
| I7 punto de inserción, `rename`, regeneración de metadatos | **Aplicado** (§2.1, §2.2). |
| I8 perfiles imprecisos | **Aplicado** (pseudocódigo §4.1). |
| I9 división de argumentos | Ya no aplica (sin argumentos libres). |
| I10 Linux arm64 | **Aplicado**: sin promesa. |
| I11 `downloader.rs` no sirve | **Aplicado**: descarga propia (§3.5). |
| I12 concurrencia | **Aplicado** (registro, `any_install_running`, `.tmp`, sin intercambio en caliente). |
| I13 M3 no funcionaría | **Aplicado**. |
| I14 plan de tests incumplía restricciones | **Aplicado** (`include_str!`, `#[ignore]` reales, generador de logs, mocks). |
| I15 cambios por defecto sin declarar | **Aplicado** (§2.3; M2 solo CSS). |
| I16 i18n | **Aplicado** (`_one`/`_other`, `Intl.ListFormat`, claves completas). |
| I17 alcance | **Parcial**: sin actualización automática ni GraalVM; Temurin se mantiene para todas las versiones (lo pide el usuario) con descripción honesta (§3.1); se mantienen los 3 perfiles pedidos. |
| I18 secciones que faltaban | **Aplicado** (aceptación, §9). |
| I19 referencias rotas | **Aplicado** (secciones en el orden 1–4 del usuario). |
| I20 M1 | **Aplicado**; agrupar en Rust queda como siguiente paso. |
| Menores | Aplicados los de datos (14 consumidores, 26 blur, 3 GiB, cifras de disco, `windows-x86`, `launcher.log`, Temurin 16 "no LTS", `lowPowerMode`, `ModpackActions`, glosario, leyenda S/M/L). Descartados: quitar el modo bajo consumo (lo pide el usuario), `RegexSet` ya eliminado, MSA/XBL se mantienen (baratos y probados con tests). Sobre "48 OK": es la salida real de `cargo test` en la referencia. |

### 10.1 Segunda pasada (v2 → v3)

Informe completo: `egm-review-2.md`. Resultado: 0 bloqueantes, 11 importantes, 12 menores; ninguna restricción dura incumplida.

| Hallazgo | Decisión |
|----------|----------|
| I1 Temurin por major en unos sitios y por component en otros | **Aplicado**: el `component` es la clave en todo (§3.3). |
| I2 `java.exe` abre consola; fallos transitorios culpaban al perfil | **Aplicado**: `run_java_probe` con `CREATE_NO_WINDOW` y clasificación por stderr (§2.1.6, §4.4). |
| I3 `regex` no es dependencia directa | **Aplicado** (§5.3). |
| I4 carrera al borrar; guardas inexistentes | **Aplicado**: renombrado atómico a `.del-*`, accesor `any_launch_in_progress()`, "rechaza" en vez de "espera" (§3.6). |
| I5 ruta del evento al modal | **Aplicado** (§4.4 pasos 4–5). |
| I6 tar con symlinks/hardlinks/permisos; zip | **Aplicado** (§3.5). |
| I7 tabla de reglas no testeable | **Aplicado**: regex literales, reglas 1 y 8 sensibles a mayúsculas, valores que no empiezan por `[`, IPv4 al final de frase, `XBL3.0` corregido (§5.3). |
| I8 caché inútil | **Aplicado**: eliminada (§5.6). |
| I9 Temurin 8 + Forge antiguo | **Aplicado**: Forge + Java 8 se queda en Mojang; afirmación marcada "a verificar"; pregunta abierta 6. |
| I10 firma de `apply_launch_tweaks` | **Aplicado**: `plan_launch_tweaks` pura + envoltorio con `AppHandle`; conversión de `major`; reglas de fallback independientes (§2.2). |
| I11 plan de tests | **Aplicado**: caché fija para tests reales, runtimes de Mojang incluidos, `carry_over_user_fields`, aceptación de M1 con vitest; generador de logs descartado. |
| m1 motivo de rechazo de I5 | **Aplicado** (corregido arriba). |
| m2 error en "Copiar" y límite de 1 MiB | **Aplicado** (§5.5, §5.7). |
| m3 lista de hosts frágil | **Parcial**: se mantiene (defensa barata) y el host rechazado se registra en el log. |
| m4 exigir "Temurin" en `-version` | **Aplicado**: basta con código 0. |
| m5 comprobar `java` y `javaw` | **Aplicado**. |
| m6 dónde va el archivo descargado | **Aplicado** (`.part`, corte por `size`). |
| m7 dos disparadores y botón "Actualizar" | **Aplicado**: un solo disparador (el lanzamiento) y sin botón "Actualizar". |
| m8 x86 | **Aplicado**. |
| m9 `UseStringDeduplication` en Bajo | **Se mantiene**: existe en G1 desde 8u20 y reduce memoria, que es el objetivo del perfil Bajo. |
| m10 `RedactContext` con un campo | **Aplicado**: parámetro `home`. |
| m11 "nombre de usuario del PC" | **Aclarado**: queda oculto como parte de la carpeta de usuario (§5.4). |
| m12 detalles | **Aplicado**: DTOs en camelCase, `validate_modpack_id` en comandos nuevos, `lowPowerMode` como excepción, mención a `damaged_java_runtimes`; el comando de depuración se eliminó. |
