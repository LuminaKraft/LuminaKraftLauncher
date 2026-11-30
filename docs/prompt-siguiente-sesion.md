# Prompt para la siguiente sesión (después de /clear)

Copia todo lo que hay debajo de la línea y pégalo en el chat nuevo.

---

Estoy preparando el launcher LuminaKraft (Tauri 2 + React + Rust) para abrir mi servidor de Minecraft (Forge 1.20.1, premium y no premium).

Antes de nada, lee estos archivos:
- `docs/estado-sesion.md`: qué está hecho, dónde y cómo comprobarlo
- `docs/mejora-5-verificar-mods.md`: opciones para que solo se entre con los mods del modpack
- `docs/prompt-siguiente-sesion.md`: el plan para decidir qué seguir (sección "Plan para decidir")

Reglas:
- No hables de la base de datos ni de Supabase: no tengo acceso. Lo de base de datos va en `docs/prompt-base-de-datos.md` para mi compañero.
- No hagas obligatorio el login de Microsoft: mi servidor acepta no premium.
- No metas mods ni plugins en el servidor.
- La carpeta no es un repo git. No hagas commits ni push sin preguntar.
- Rust está en `C:\Users\mokik\.cargo\bin` (en Git Bash: `export PATH="/c/Users/mokik/.cargo/bin:$PATH"`).
- Después de cada cambio, pasa `npm run lint`, `npm run test`, `cargo check` y `cargo test`. Clippy tiene 47 avisos que ya estaban antes; no puede haber más.
- Las pruebas e2e se lanzan una detrás de otra (`--test-threads=1`); el comando está en `docs/estado-sesion.md`.
- No toques la instancia `a0d057cc-…` (One Piece World 2). Leerla sí se puede.
- Explícame todo en español y sin tecnicismos innecesarios.

**Primera tarea: opción A de la mejora 5 (solo lectura, sin cambiar código).**
Forge 1.20.1 ya rechaza a quien le falte un mod de contenido del servidor o lo tenga en otra versión. Quiero comprobar que mi servidor tiene todos los de contenido y ninguno de los que son solo de cliente:
1. Lee los `.jar` de `%APPDATA%\LKLauncher\instances\a0d057cc-…\mods` sin modificarlos. Mira en cada uno `META-INF/mods.toml` (las dependencias con `side`, y si declara `displayTest = "IGNORE_SERVER_VERSION"` o `"IGNORE_ALL_VERSION"`) para saber si es solo de cliente o de contenido.
2. Dame una tabla: mod, versión, tipo (contenido / solo cliente / dudoso) y por qué.
3. Dame una lista corta de "lo que debe tener el servidor" y "lo que NO debe tener".
4. Dame una prueba de 5 minutos para confirmar que el servidor rechaza a quien le falta un mod de contenido.

Cuando termines, dime en 5 líneas en qué punto estamos y qué propones hacer después, según el plan de `docs/prompt-siguiente-sesion.md`.

---

## Plan para decidir qué seguir

Ordenado de más a menos importante para el día de apertura.

| # | Qué | Quién | Por qué importa | Coste |
|---|---|---|---|---|
| 1 | **Opción A: comprobar los mods del servidor** (la primera tarea del prompt) | Claude (lectura) + tú (prueba) | Confirma que Forge ya echa a quien no tenga los mods correctos | Pequeño |
| 2 | **Login en el servidor no premium** | Tú / compañero | Sin él, cualquiera puede entrar con el nombre de otro (incluido un admin). Es el mayor hueco | Depende de la solución |
| 3 | **Base de datos y seguridad** (`docs/prompt-base-de-datos.md`) | Compañero | Hay fallos que dejarían a alguien hacerse admin y subir malware | Mediano |
| 4 | **Instalar tu modpack desde cero** y comprobar que no falla ningún mod | Tú | Si un mod no se puede descargar, los jugadores se quedan atascados | Pequeño |
| 5 | **Prueba con la app abierta** (`npm run tauri:dev-stable`, necesita `.env.local`) | Tú + Claude | Nada de la interfaz se ha visto funcionando todavía; en `docs/estado-sesion.md` hay comprobaciones de 1-5 min por mejora | Mediano |
| 6 | **Preparar la release**: pasar la carpeta a git, CHANGELOG, `npm run release:patch` | Tú + Claude | Sin git, `release.js` no puede crear la versión ni lanzar la compilación | Pequeño-mediano |
| 7 | **Opción B de la mejora 5** (whitelist por RCON) | Claude (launcher) + compañero (servidor) | Cubre los mods solo de cliente (X-ray…), pero un tramposo decidido se la puede saltar | Mediano |
| 8 | 🟡-21: unificar los 4 comandos de instalación | Claude | Limpieza interna; mejor después de abrir | Mediano |

**Cómo decidir:**
- Si el servidor es **no premium**, el punto 2 va antes que todo lo demás.
- Los puntos 1, 3 y 4 se pueden hacer a la vez: cada uno lo hace una persona distinta.
- No saques la release (6) sin haber hecho la prueba con la app abierta (5).
- La opción B (7) solo si después de la A te preocupan los mods de cliente y tu compañero puede cerrar RCON a internet.
