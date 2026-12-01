# Pruebas que solo se pueden hacer en producción

Para quien tiene acceso a la Supabase de producción. Escrito el 2026-12-01, para el PR
LuminaKraft/LuminaKraftLauncher#75 (rama `chore/mejoras-bloque-d`).

Todo lo demás ya se probó en local (ver `pendientes-mejoras.md` → "Pruebas con el juego
abierto"). Esto no se puede probar en local porque el inicio de sesión pasa por
luminakraft.com, que usa la base de datos de producción.

## Cómo probar

- Usa la app de la rama (`npm run tauri:dev-stable` con tu `.env.local` de producción) o un
  instalador hecho con `npm run tauri:build`.
- Para borrar la cuenta usa **una cuenta de prueba**, nunca la tuya.
- Marca cada punto con ✅ o ❌. Si algo falla, apunta qué pasó y adjunta el log de
  Ajustes → Soporte → "Copiar log censurado".

## 1. Cuenta

- [ ] **Iniciar sesión con la cuenta LuminaKraft.** Se abre luminakraft.com en el navegador,
      inicias sesión y el launcher vuelve con tu nombre y tu avatar en la barra lateral.
- [ ] **Cerrar sesión y volver a entrar.** Tras reiniciar el launcher sigues dentro.
- [ ] **Vincular Discord.** Desde Cuenta. Al volver se ve tu usuario de Discord.
- [ ] **Sincronizar roles de Discord.** Tus roles del servidor salen en Cuenta y el
      launcher te da los permisos que tocan (admin, partner…).
- [ ] **Borrar la cuenta** con "Eliminar Cuenta" (cuenta de prueba). Te saca de la sesión y no puedes volver a
      entrar con ella.

## 2. Publicar modpacks (como admin y como partner)

- [ ] **Se ve el apartado de publicar** con una cuenta admin y con una partner. Con una
      cuenta normal no aparece.
- [ ] **Publicar un modpack nuevo**: sube el ZIP, las imágenes y la ficha, y aparece en
      Explorar.
- [ ] **Editar un modpack**: cambia la descripción o una imagen y se ve al recargar.
- [ ] **Subir una versión nueva** de un modpack publicado.
- [ ] **Actualizar en el launcher**: con la versión anterior instalada, el launcher avisa de
      que hay una nueva, la actualiza y el juego arranca. Antes se hace sola una copia de
      `saves/` (se ve en las opciones del modpack). *Esto es lo único de instalar que no se
      pudo probar en local.*

## 3. Catálogo

- [ ] **Explorar muestra los modpacks reales** con sus logos, portadas e insignias.
- [ ] **Estadísticas** (descargas, jugadores) y **reseñas** se ven en el detalle.
- [ ] **Instalar un modpack de CurseForge desde Explorar** (usa el proxy de producción): se
      descargan todos los mods y el juego arranca.

## 4. Mods del servidor (mejora 5, opción A)

El servidor ya rechaza a quien no tenga los mismos mods de contenido; esto lo hace Forge
solo. Detalle en `mejora-5-verificar-mods.md`. Unos 10 minutos en el servidor de pruebas:

- [ ] 1. La carpeta `mods/` del servidor y la del modpack tienen los mismos mods de
      contenido (bloques, objetos, mobs, máquinas), con la misma versión.
- [ ] 2. Con el modpack tal cual, entras.
- [ ] 3. Quitas un mod de contenido del cliente (guárdalo aparte): Forge te rechaza con la
      lista de mods que faltan.
- [ ] 4. Lo vuelves a poner con otra versión: también te rechaza.
- [ ] 5. Añades al cliente un mod de contenido que el servidor no tiene: también te rechaza.
- [ ] 6. Dejas todo como estaba.

⚠️ Si el servidor es no premium (`online-mode=false`) y no tiene plugin de login, cualquiera
puede entrar con el nombre de otro, incluido un admin. Es más grave que lo de los mods.

## 5. Para revisar

- **"IPC custom protocol failed, Tauri will now use the postMessage interface"** sale en la
  consola de la versión release. Causa probable: la CSP de `src-tauri/tauri.conf.json` no
  incluye `ipc: http://ipc.localhost` en `connect-src`, que Tauri 2 necesita para su canal
  rápido. La app funciona igual (usa el canal lento). Se puede arreglar y comprobar con un
  instalador local, sin producción.
- **Discord Rich Presence:** a algunos les sale un "?" en vez del logo de LuminaKraft. La
  imagen `luminakraft` existe en la app del Developer Portal, así que lo normal es que sea
  la caché de su Discord: recargar con Ctrl+R o esperar unas horas. El botón "Descargar
  launcher" solo lo ven los demás, nunca uno mismo.
