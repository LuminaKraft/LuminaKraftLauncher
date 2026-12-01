# Prompt para la siguiente sesión

Copia todo lo que hay debajo de la línea y pégalo en el chat nuevo.

---

Sigo con el launcher LuminaKraft (Tauri 2 + React 19 + Rust). Explícamelo todo en español y sin tecnicismos innecesarios. Antes de tocar código que no esté ya acordado aquí, dime qué vas a hacer y espera mi OK.

Lee primero: CLAUDE.md, docs/fallos-0.1.12.md (la lista de fallos de la revisión EGM, con archivo:línea y arreglo) y docs/novedades-0.1.11.md. Mira `git log --oneline main..HEAD` y `git status`.

## Estado (2026-12-01, noche)

- `main` ya tiene fusionados los PR #75 (mejoras) y #76 (diseño v2 + CHANGELOG 0.1.11) y el commit `fdbcb7d` "Release v0.1.11-beta.1 (pre-release)" con su tag `v0.1.11-beta.1` (sin firmar, con mi OK: no tengo clave GPG).
- **La beta.1 NO se publicó**: la build de Windows falló por una descarga corrupta de NSIS de Tauri ("hash mismatch of downloaded file", fallo puntual de GitHub, no de nuestro código). La release es un **borrador** que nadie recibe. Decidí no publicarla e ir directo a la **beta.2** con los arreglos.
- Rama de trabajo: **`fix/0.1.11-beta2`** (sale de `main`), 13 commits, **sin subir**. Todo pasa: `npm run lint`, `npm run test` (179), `cargo clippy --all-targets -- -D warnings`, `cargo test` (147), y `cargo test e2e_cancel -- --ignored` con `LK_E2E_MRPACK_URL=https://cdn.modrinth.com/data/1KVo5zza/versions/2ZbcYfCj/Fabulously.Optimized-5.4.1.mrpack LK_E2E_LOADER_VERSION=0.14.23`.

## Arreglos ya hechos (números de docs/fallos-0.1.12.md)

1 mods del jugador apartados en `removed-by-update/<fecha>/` en vez de borrados · 2 shaders ya no bloquean el lanzamiento · 3 y 7 ajustes que volvían atrás + refresco del token de Microsoft · 4 tiempo de juego doble · 5 manifiesto de prereleases (ahora usa el `latest.json` de tauri-action y rechaza publicar si falta una plataforma o firma; se borró `scripts/generate-prerelease-manifest.cjs`) · 6 rutas e ids sin validar (seguridad) · 9 `known-errors.json` remoto validado · 11 lock de instalación antes del spawn (parcial: la extracción en curso no se puede abortar; se reintenta el borrado) · 12 auto-update no reinicia con el juego abierto · 13 cambio de versión con guard y desactivado jugando · 14 importar dos veces el mismo ZIP · 15 diagnóstico de crash con `latest.log` viejo · 16 Detener antes de arrancar (`LAUNCH_CANCELLED`) · 17 ventana escondida si el juego muere al instante · 18 disco lleno ≠ red (`DISK_WRITE_ERROR` + aviso traducido), reintentos de 20 a 2, y 206 mal reanudado · 22 Discord (ajuste leído en vivo + reintento cada 15 s).

## Lo que queda, en este orden

1. **Importantes que faltan:** 8 (cambiar carpeta de datos: copiar a carpeta vacía, reiniciar al momento, bloquear si hay juego/descargas/copias, volver a la de por defecto si no existe), 19 (copias de mundos dentro del lock y no perder la copia buena), 20 (integridad: official/partner sin `integrity` → pedir Reparar en vez de migrar; firmar `category` y permisos SIN invalidar las firmas actuales — pensarlo bien y preguntarme), 21 (OAuth: devolver el Origin validado para `www.`; el nonce necesita cambios en luminakraft.com, solo apuntarlo), 23 (`Mutex` en `secure_store`). Del revisor de instalación: actualización cancelada deja mods de dos versiones (avisar "repara antes de jugar" o marcar la instancia). El 10 (endpoint de `latest.json`) lo dejé como está: el canal de prereleases depende de `main/latest.json`; explícamelo si propones cambiarlo.
2. **Menores** (sección 🟡 de docs/fallos-0.1.12.md), un commit cada uno o agrupados por archivo.
3. Marcar en docs/fallos-0.1.12.md qué está hecho y añadir los arreglos al CHANGELOG [0.1.11] (sección Bug Fixes, en inglés).
4. Probar en la app de escritorio lo que se pueda (cancelar, crash, Discord, importar dos veces). Truco: `$env:WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS = '--remote-debugging-port=9222'` y leer/pulsar desde 127.0.0.1:9222; la ventana de elegir archivo la manejo yo. `.mrpack` de Cobblemon: `C:\Users\mokik\AppData\Roaming\horizon\ports\downloads\Cobblemon Official Modpack [Fabric] 1.8.4.mrpack` (sus mods ya están en caché: se instala en segundos).
5. **Pregúntame** antes de subir `fix/0.1.11-beta2` y abrir el PR a `main` (merge commit). Puedo fusionarlo yo si me lo dices.
6. **Beta 2:** desde `main`, `npm run release -- 0.1.11-beta.2` (NO `release beta 2`: daría 0.1.10-beta.2, más vieja que 0.1.10). El script firma con GPG y falla: crear a mano `git commit -m "Release v0.1.11-beta.2 (pre-release)"` y `git tag -a v0.1.11-beta.2 -m "Version 0.1.11-beta.2 (pre-release)"`. Comprobar que los tests de `main` pasan en GitHub y **preguntarme antes del push** (`git push origin main` y `git push origin v0.1.11-beta.2`). Si Windows vuelve a fallar por NSIS, reintentar el job (`gh run rerun <id> --failed`).
7. Después, la **0.1.12** irá aparte (lo nuevo que pida), no esta lista.

## Pendiente de otros / apuntado

- Lista para mi compañero (producción): `docs/pruebas-produccion.md`.
- Discord: renombrar la app en el Developer Portal a "LuminaKraft Launcher" (lo hago yo). A mis compañeros les salía "?" en vez del logo: probablemente caché de Discord (Ctrl+R).
- `generate-troubleshooting.yml` falla siempre (le falta `permissions: contents: write`) — es de los menores.
- La descripción automática de la release no saca las novedades del CHANGELOG (menor).

## Reglas

- No hay key de Supabase de producción ni la habrá: nada que dependa de `.env.local`.
- El login de Microsoft no es obligatorio (el servidor acepta no premium).
- Nada de base de datos, esquema ni funciones de Supabase en este repo.
- Ni push ni PR sin preguntar. Commits pequeños, Conventional Commits, sin línea Co-Authored-By.
- Antes de cada commit: `npm run lint`, `npm run test` y, si tocas Rust, `cd src-tauri && cargo check && cargo clippy --all-targets -- -D warnings && cargo test`. Ojo: encadenar con `| tail` oculta el código de salida; usa `set -o pipefail`.
- Para editar archivos con `\n`, `\\` o `\0` dentro de cadenas, usa la herramienta Edit o un script .py en un archivo (los heredoc de Python en bash rompen los escapes).
