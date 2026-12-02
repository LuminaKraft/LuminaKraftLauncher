# Guía de pruebas

Cómo comprobar que un cambio no rompe nada antes de commitear. La lista oficial
vive en `CLAUDE.md` (sección *Pre-commit checklist*); esta guía la explica.

> Esta guía sustituye a la anterior, que describía el arreglo de un problema de
> releases (flag `--prerelease`, workflow rápido con tags `test-*`, repositorio de
> releases público) que ya no existe en el repositorio.

## Antes de cada commit

```bash
npm run lint      # ESLint + comprobación de claves i18n (debe terminar con 0 avisos)
npm run test      # Vitest (jsdom), una sola pasada
cd src-tauri
cargo check
cargo clippy -- -D warnings
cargo test
```

CI ejecuta lo mismo en `.github/workflows/test.yml`. Además hay un job
informativo de seguridad (`npm audit` y `cargo audit`) que no rompe el build.

## Frontend (Vitest)

- Los tests viven junto al código, en carpetas `__tests__/`.
- `npm run test:watch` para desarrollar, `npm run test:coverage` para cobertura.
- El entorno compartido se configura en `src/test/setup.ts`.

## Backend (Rust)

- Los tests están como `#[cfg(test)]` dentro de cada módulo.
- `utils/test_server.rs` levanta un servidor local para probar descargas sin red.
- Los tests marcados `#[ignore]` no se ejecutan por defecto. El principal es
  `e2e_tests.rs`: instala un modpack real de Modrinth (descarga Minecraft, Java y
  cientos de MB de mods). Se lanza a mano:

  ```bash
  LK_E2E_MRPACK_URL=<url .mrpack> LK_E2E_LOADER_VERSION=<version de fabric> \
    cargo test e2e_ -- --ignored --nocapture
  ```

  `LK_E2E_KEEP=1` conserva la instancia al terminar. Detalles en la cabecera del archivo.

## Prueba manual (obligatoria si tocas instalación o lanzamiento)

```bash
npm run tauri:dev-stable
```

Con Supabase local (`supabase start` en el repo Backend, ver `CLAUDE.md`):

1. Instalar un modpack de la lista de ejemplo y comprobar que se verifica la integridad.
2. Importar un `.mrpack` de Modrinth (no necesita proxy).
3. Lanzar la instancia y confirmar que se abre Minecraft.

El inicio de sesión no funciona de punta a punta en local (el token de producción
lo rechaza el Supabase local), así que publicar o editar perfil no se puede probar así.

## Probar una release

Las releases salen de tags `v*` con `npm run release:*` (ver `RELEASE_WORKFLOW.md`).
Antes de etiquetar: actualizar `CHANGELOG.md` y comprobar que la versión coincide en
los cuatro archivos que sincroniza `scripts/release.js`.
