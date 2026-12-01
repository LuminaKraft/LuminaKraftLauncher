# Prompt para la siguiente sesión (después de /clear)

Copia todo lo que hay debajo de la línea y pégalo en el chat nuevo.

---

Sigo con el launcher LuminaKraft (Tauri 2 + React 19 + Rust). Quiero terminar lo que falta, pero **primero hazme un plan y espera mi OK**. No toques código ni hagas commits hasta que te diga que sí.

## Antes de nada, lee

- `CLAUDE.md`: comandos, comprobaciones antes de cada commit y formato de los commits.
- `docs/pendientes-mejoras.md`: lo que está hecho, lo que falta y lo que se puede y no se puede probar sin la key de producción (sección "Sin la key de Supabase de producción").
- `docs/design/diseno-visual.md`: solo las partes marcadas como "versión 2" (las fases 0 a 5 de la versión 1 ya están hechas).
- `docs/mejora-5-verificar-mods.md`: la decisión sobre comprobar los mods del jugador (opción A).
- Mira `git log --oneline main..HEAD` y `git status` para ver el estado real. Si algo de los documentos no cuadra con el código, dímelo.

## Cómo está todo (2026-12-01)

- Rama actual: `chore/mejoras-bloque-d`. Las ramas están apiladas: `trabajo-local` → `chore/mejoras-bloque-b` → `-c` → `-d`, con `main` ya mezclado en `-d`. Hay unos 75 commits sin subir. **Nada está subido.**
- Sin commit: `.claude/launch.json` (para ver la web en el navegador integrado), `docs/design/java-jvm-logs-perf.md` y `docs/prompt-diseno-visual.md`. `src-tauri/Cargo.toml` sale como modificado solo por los saltos de línea.
- Lint, tipos, los tests de JS (unos 165) y `cargo clippy -- -D warnings` + `cargo test` pasan.
- Probado: instalar un `.mrpack` real con el test e2e, todas las pantallas nuevas en el navegador con la Supabase local, y la ventana "ZIP dañado" en la app de escritorio.

## Reglas

- **No hay key de Supabase de producción ni la va a haber.** Todo se prueba con la Supabase local (`npx supabase start` en `..\LuminaKraftLauncher-Backend`, con Docker abierto) y modpacks `.mrpack`. No planees nada que dependa de `.env.local`. Lo que solo se puede probar en producción (login de la cuenta LuminaKraft, Discord, publicar) va a una lista para mi compañero.
- No hagas obligatorio el login de Microsoft: el servidor acepta jugadores no premium.
- Nada de base de datos, esquema o funciones de Supabase en este repo: eso es del repo Backend.
- No hagas push ni abras PR sin preguntar. Commits pequeños, un cambio por commit, formato Conventional Commits y sin línea `Co-Authored-By`.
- Antes de cada commit: `npm run lint`, `npm run test`, y si tocas Rust `cd src-tauri && cargo check && cargo clippy -- -D warnings && cargo test`.
- Explícamelo todo en español y sin tecnicismos innecesarios.

## Lo que falta (para que hagas el plan)

1. **Subir el trabajo.** Decidir cómo: un PR por bloque, un solo PR, o juntar las ramas. Explícame las opciones y recomiéndame una.
2. **Probar con el juego abierto** (app de escritorio + `.mrpack` en modo sin conexión): esconder en la bandeja al jugar, el diálogo de crash, las copias de `saves/` al actualizar o reinstalar y restaurarlas, que se conserve la RAM, Temurin por modpack, perfiles de JVM, copiar y compartir el log censurado, y cancelar una instalación. Dime qué tengo que hacer yo con mis manos y qué puedes comprobar tú. Para cada cosa, dame una prueba de menos de 5 minutos.
3. **Discord Rich Presence:** tengo que crear la aplicación en el Developer Portal de Discord. Dime los pasos exactos y dónde pegar el Application ID (`DISCORD_APP_ID` en `src-tauri/src/discord_presence.rs`).
4. **Diseño visual, versión 2:** formularios de publicar y editar, asistente de primer inicio, ventana de opciones del modpack, colores de marcas en un archivo propio, nombres técnicos de Ajustes, mayúsculas en castellano, año fijo "© 2025" y pie de la barra lateral. Agrúpalo y dime qué vale la pena hacer antes de abrir el servidor.
5. **Opcionales:**
   - 2 avisos antiguos de `cargo clippy --all-targets` (`integrity.rs:384`, `log_batch.rs:65`);
   - probar CurseForge en local con mi propia key de CurseForge;
   - revisar si de la mejora 5 (opción A) queda algo por hacer en el servidor.
6. **Lista para mi compañero:** lo que solo se puede probar en producción, para que lo pruebe él.
7. **Publicar una versión:** CHANGELOG y `npm run release:*`, cuando todo lo anterior esté probado.

## Qué quiero que me devuelvas primero

Un plan corto con:
- el orden que recomiendas y por qué;
- para cada punto, qué archivos toca, qué riesgo tiene y si necesita algo de mí (probar a mano, crear algo, decidir);
- el coste estimado en una línea;
- lo que propones dejar fuera.

Después espera mi OK y vamos punto por punto.
