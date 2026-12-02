# Plan: smoke test e2e de instalar un `.mrpack` (propuesta, sin implementar)

## Punto de partida (ya existe parte)

`src-tauri/src/e2e_tests.rs` ya tiene tres tests `#[ignore]` que ejecutan la instalación
real contra un modpack público de Modrinth:

- `e2e_install_modrinth_pack`: instalación, rechazo de una segunda instalación concurrente
  (`INSTALL_IN_PROGRESS`), sin archivos `.part`/`temp_extract` sobrantes, todos los `.jar`
  son ZIP válidos, y una actualización conserva un mod añadido a mano.
- `e2e_cancel_install`: cancelar durante la descarga y poder reinstalar sin bloqueo.
- `e2e_measure_modrinth_install`: medición con red mala (`scripts/flaky-proxy.mjs`).

Se lanzan a mano con `LK_E2E_MRPACK_URL` y `LK_E2E_LOADER_VERSION`. Lo que **falta** es:

1. Que se ejecuten solos (hoy nadie los corre en CI).
2. Cubrir la capa de arriba: verificación de integridad y la UI/IPC (el frontend llamando a los comandos).
3. Cubrir el lanzamiento (que Minecraft arranque).

## Objetivo

Detectar en minutos, antes de etiquetar una release, que «instalar → verificar integridad →
(lanzar)» sigue funcionando. No sustituye al smoke manual del checklist; lo hace repetible.

## Propuesta en tres niveles

### Nivel 1: Rust, en CI programado (esfuerzo bajo, valor alto)

- Workflow nuevo `e2e.yml` con `workflow_dispatch` y `schedule` semanal (no en cada push:
  descarga cientos de MB). Runner `ubuntu-latest` con las mismas dependencias de `test.yml`.
- Ejecuta `cargo test e2e_install_modrinth_pack e2e_cancel_install -- --ignored --nocapture`.
- Fija un modpack pequeño y estable (variables `LK_E2E_MRPACK_URL` / `LK_E2E_LOADER_VERSION`
  como *repository variables*, no secretos: son públicos). Elegir uno con pocos mods para
  mantenerlo bajo ~5 min.
- Cache de `~/.local/share/...` de LuminaKraft para no bajar Minecraft y Java cada vez.
- Falla → abre aviso (el job rojo ya basta; no hace falta integración extra).

**Añadir un test `e2e_verify_integrity`**: tras instalar, llamar a la verificación (la misma
función que usa `verify_instance_integrity`) y comprobar que pasa; luego alterar un `.jar` y
comprobar que falla con el motivo esperado. Hoy la integridad v2 (SHA256+HMAC de
`mods/*.jar` y `resourcepacks/*.zip`) solo tiene tests unitarios.

### Nivel 2: IPC real con la app (esfuerzo medio)

Probar el camino `frontend → invoke → comando` que el refactor de `commands/` podría romper
sin que el compilador lo vea (nombre de comando mal escrito en el frontend).

- Opción A, barata: un test Vitest que lea `src/**/*.ts(x)`, extraiga todos los
  `invoke('nombre')` y compruebe que cada nombre aparece en `generate_handler!` de `main.rs`
  (y al revés, para detectar comandos huérfanos). Sin arrancar nada. **Recomendada.**
- Opción B: `tauri-driver` + WebdriverIO. Funciona en Windows y Linux, **no en macOS**; añade
  mantenimiento (versión de WebView2/WebKitGTK). Solo si A se queda corta.

### Nivel 3: lanzar el juego (esfuerzo alto, dejar para después)

Arrancar Minecraft de verdad necesita pantalla, GPU o `xvfb`, y cuenta Microsoft en online.
En offline, con `xvfb-run` en Linux, se puede comprobar «el proceso arranca y llega a
`Setting user:` en el log» y matarlo. Viable, pero frágil; no lo haría hasta que 1 y 2 estén
estables.

## Supabase local en el plan

- **Instalar un `.mrpack` no necesita Supabase** (CLAUDE.md: «Modrinth `.mrpack` imports need
  no proxy»). El nivel 1 puede correr sin Docker.
- Listar modpacks del catálogo sí usa el Supabase local con `supabase/seed.sql` del repo Backend.
  Para un test de «catálogo → instalar» habría que levantar `supabase start` en CI (Docker,
  ~2 min) y clonar el repo Backend. Útil, pero fuera del primer paso.
- Iniciar sesión **no se puede probar de punta a punta en local** (ver CLAUDE.md); no incluirlo.

## Riesgos

- Dependencia de Modrinth y de un modpack público: si lo borran, el test falla sin culpa del
  código. Mitigar con una variable fácil de cambiar y, si molesta, un `.mrpack` propio en un
  release de GitHub con hash fijado.
- Tiempo y datos: por eso programado/manual y con caché.
- Los tests escriben en la carpeta de datos real del launcher (`lk-selftest`). En CI es
  desechable; en local, avisar en la guía (ya hay `LK_E2E_KEEP`).

## Orden de trabajo

1. `e2e.yml` manual + semanal con los dos tests existentes (medio día).
2. `e2e_verify_integrity` (medio día).
3. Test de nombres de comandos IPC en Vitest (1-2 h).
4. Decidir sobre tauri-driver y lanzamiento según cuántos fallos reales detecten 1-3.
