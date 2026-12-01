# Prompt para quien tiene acceso a Supabase, R2 y el servidor

Copia todo lo que hay debajo de la línea y pégaselo a tu compañero (o a su asistente de IA).
Los archivos que menciona están en esta misma carpeta del launcher: `docs/sql/`.

---

Hola. Vamos a abrir un servidor de Minecraft (acepta jugadores premium y no premium) con el launcher LuminaKraft (Tauri + React; backend en Supabase, ZIPs en Cloudflare R2). Revisando el código del launcher salieron problemas de seguridad que **solo se pueden arreglar en Supabase, R2 o el servidor de Minecraft**. Desde el launcher no se puede, porque la clave anon va dentro de la app y cualquiera puede usarla.

Reglas:
- Primero revisa y cuéntame qué encuentras. No cambies nada en producción sin probarlo antes en una **branch de Supabase**.
- Al terminar cada punto, dime: qué había, qué cambiaste y cómo lo comprobaste.
- Si algo ya está bien, dilo y pasa al siguiente.

## Paso 0. Diagnóstico (solo lectura, 5 min)

Ejecuta `docs/sql/01-revisar-seguridad.sql` en el SQL Editor y guarda los resultados. Dice qué tablas tienen RLS, qué políticas hay, qué columnas de `users` puede cambiar un usuario normal y si un anónimo ve las URLs de los ZIP.

## 1. 🔴 Un usuario puede hacerse admin o partner (tabla `users`)

- El launcher hace `update users set ... where id = <yo>` directamente desde el cliente. Escribe columnas como `is_minecraft_verified`, `microsoft_id`, `minecraft_uuid`, `is_discord_member`, `has_partner_role`, `partner_id` y `discord_roles`.
- Si la RLS de UPDATE es solo `auth.uid() = id`, cualquiera puede ponerse `role = 'admin'` o `has_partner_role = true` desde la consola. Con eso podría subir un ZIP con malware a un modpack oficial, y todos los jugadores lo instalarían como actualización obligatoria.
- **Arreglo preparado:** `docs/sql/02-proteger-users.sql`. Es un trigger que impide al usuario normal darse privilegios y le deja limpiarlos al desvincular Discord. Aplícalo en una branch y prueba: login, vincular y desvincular Discord, vincular Microsoft. Las pruebas están al final del archivo. Después, pásalo a producción.
- Idealmente, la verificación de Minecraft (`is_minecraft_verified`, `minecraft_uuid`) debería hacerla una edge function que compruebe el token de Microsoft, no el cliente. Dime si te parece viable.

## 2. 🔴 Edge functions que confían en el cliente

Revisa el código de estas funciones:
- **`sync-discord-roles`**:
  - el usuario debe salir del **JWT** (`sub`), nunca de un `userId` del cuerpo de la petición;
  - el ID de Discord debe salir de **`auth.identities`** (verificado por OAuth), nunca de `users.discord_id`. El cliente puede escribir ese campo, así que un atacante podría poner el ID de un partner y quedarse con sus roles.
- **`delete-account`**: el usuario debe salir del JWT. Si usa el `userId` del cuerpo, cualquiera puede borrar la cuenta de otro.
- **`upload-modpack-file`**, **`get-r2-presigned-url`** y **`register-modpack-upload`**: deben comprobar **en el servidor** que el usuario del JWT es dueño o colaborador del modpack (o admin). El launcher lo comprueba antes de llamar, pero eso se puede saltar.

## 3. 🟠 Cualquiera puede descargar todos los ZIP sin launcher ni cuenta

- Los ZIP están en R2 con URL pública permanente (`cdn.luminakraft.com`), y la URL está en `modpack_versions.file_url`.
- Si la política SELECT deja a `anon` leer esa columna, se pueden bajar todos los ZIP, incluidos los de modpacks inactivos o en borrador. El filtro `is_active` solo se aplica en el cliente.
- **Mínimo:** que la RLS no devuelva `file_url` de modpacks inactivos.
- **Ideal:** bucket privado y una edge function que dé una URL firmada de 5–10 min solo si el modpack está activo. ⚠️ Si haces esto, avísame: el launcher tendría que pedir esa URL antes de descargar, y hay que cambiarlo a la vez.

## 4. 🟠 Abuso del proxy de CurseForge

- `curseforge-proxy` usa nuestra API key. Cualquiera con la anon key puede llamarlo en bucle, gastar la cuota y hacer que CurseForge nos bloquee. Entonces nadie podría instalar.
- **Arreglo:**
  - límite por IP y por usuario;
  - aceptar solo los endpoints que usa el launcher (`POST /mods/files` y `POST /mods`);
  - cachear las respuestas, porque los datos de un archivo de CurseForge no cambian.

## 5. 🟡 Límite de descargas anónimas

- El launcher dice "3 por hora". Ahora se cuenta cada intento, también los que fallan: un jugador con dos fallos de red se queda bloqueado. Si el límite es por IP, varias personas de la misma casa chocan entre sí.
- **Arreglo:**
  - contar solo las descargas completadas, o eximir el modpack oficial del servidor;
  - revisar si el límite es por IP o por `clientToken`.

## 6. 🟡 Anti-trampas: hay que hacerlo en el servidor de Minecraft

- La clave que firma la lista de archivos del launcher está en el código, y el repositorio es público, así que un tramposo puede saltársela. Es solo una protección contra errores.
- **Arreglo real:**
  - el servidor en `online-mode` si es premium, o un plugin de login si es no premium;
  - Forge/NeoForge ya rechazan clientes con mods de red distintos;
  - para minimapas, X-ray y similares, un anticheat del lado del servidor.

## 7. 🟠 Clave del auto-updater

- Si se filtra la clave privada del updater de Tauri, alguien puede publicar una "actualización" con malware para todos.
- Comprueba que:
  - está solo en GitHub Secrets (`TAURI_SIGNING_PRIVATE_KEY` + contraseña);
  - no hay copias en `.env` ni en ningún PC compartido;
  - la organización de GitHub tiene 2FA obligatorio.

## 8. Recomendado

- Mete la carpeta `supabase/` (migraciones y funciones) en el repositorio, para poder revisarla junto al launcher.

## Orden

Paso 0 → 1 → 2 → 3 → 4 → 7 → 5 → 6.
