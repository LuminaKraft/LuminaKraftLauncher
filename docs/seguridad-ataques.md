# Qué pasaría si alguien ataca LuminaKraft

Análisis hecho leyendo el código del launcher (Rust + React).

**Lo que NO se ha podido ver:**
- La configuración real de Supabase: políticas RLS, permisos y código de las edge functions. No está en este repositorio.
- El bucket de R2.

Todo lo que depende de eso va marcado como **[sin confirmar]**. Para confirmarlo, ejecuta `docs/sql/01-revisar-seguridad.sql` en el SQL Editor de Supabase. Es solo lectura.

Cada escenario indica **cómo lo haría el atacante**, **qué conseguiría** y **cómo se arregla**. Los ataques van ordenados por gravedad.

---

## 1. Escalada a admin y malware para toda la comunidad 🔴 [sin confirmar: depende de la RLS]

**Cómo:**
1. El launcher actualiza la tabla `users` directamente desde el cliente (`src/services/supabaseClient.ts:100`), con la clave pública que va dentro del launcher.
2. Cualquiera que tenga cuenta puede sacar su token de sesión desde las DevTools del launcher o con un proxy.
3. Con ese token puede lanzar el mismo `UPDATE`, pero con otras columnas: `role = 'admin'`, `has_partner_role = true`, `partner_id = <id de un partner>`.

**Qué consigue:** si la RLS deja actualizar la propia fila sin limitar columnas:
- se hace admin o partner;
- puede editar modpacks oficiales y subirles un ZIP nuevo con un `.jar` malicioso;
- el launcher avisa a todos los jugadores de que hay actualización (ahora, tras el bloqueante 7, la actualización es incluso obligatoria). Instalan el malware creyendo que es una actualización vuestra, y el ZIP pasa la comprobación SHA256 porque el hash lo publica el propio atacante.

**Arreglo:**
- `docs/sql/02-proteger-users.sql`: un trigger que impide a un usuario normal cambiar `role`, `is_active` o `is_verified`, y darse `has_partner_role`, `partner_id` o roles de Discord. Sí puede limpiarlos al desvincular Discord, así que no rompe ningún flujo actual del launcher. Aplícalo primero en una branch de Supabase.
- Comprueba que `upload-modpack-file` vuelve a verificar **en el servidor** que el usuario es dueño o colaborador del modpack. Ahora el cliente lo comprueba antes de llamar (`verifyModpackOwnership`), pero esa comprobación se puede saltar. **[sin confirmar]**

## 2. Robar roles de partner suplantando a otro en Discord 🔴 [sin confirmar: depende de `sync-discord-roles`]

**Cómo:**
1. Al vincular Discord, es el cliente quien escribe `discord_id` en `users` (`authService.ts:773`). El trigger del punto 1 no lo puede impedir sin romper la vinculación.
2. Un atacante pone en su fila el `discord_id` de un partner. Ese ID es público: basta con activar el modo desarrollador de Discord.
3. Después llama a `sync-discord-roles`.

**Qué consigue:** si la edge function lee los roles del servidor de Discord usando `users.discord_id`, el atacante recibe los roles de ese partner (`has_partner_role` y `partner_id`). Con eso puede gestionar los modpacks del partner, y vuelve a ser posible el escenario 1.

**Arreglo:**
- `sync-discord-roles` debe sacar el ID de Discord de `auth.identities`, que guarda el ID verificado por OAuth, y **nunca** de `users.discord_id`.
- También debe usar el usuario del JWT, no un `userId` que venga en el cuerpo de la petición. Lo mismo vale para `delete-account`: si confía en el cuerpo, cualquiera puede **borrar la cuenta de otro**.

## 3. Descargar vuestros modpacks enteros sin el launcher y sin cuenta 🟠 [sin confirmar: depende de la RLS de `modpack_versions` y de R2]

**Cómo:**
1. Los ZIP se guardan en R2 con una URL pública permanente (`VITE_R2_PUBLIC_URL`, `cdn.luminakraft.com`).
2. La URL está en `modpack_versions.file_url`.
3. Si la política SELECT deja a `anon` leer esa columna, basta con esta consulta: `curl https://<proyecto>.supabase.co/rest/v1/modpack_versions?select=file_url -H "apikey: <anon key>"`.
4. La anon key va dentro del launcher, así que es pública por diseño.

**Qué consigue:**
- descargar **todos** los ZIP, con overrides, configs y mods propios incluidos;
- incluidos los de modpacks **inactivos o en borrador**, porque el filtro `is_active` solo se aplica en el cliente (`launcherService.ts:562`);
- sin dejar rastro en vuestras estadísticas.

**Arreglo:**
- Bucket R2 privado, y una edge function que devuelva una URL firmada de 5–10 minutos solo si el modpack está activo y el usuario tiene acceso.
- Mientras tanto, como mínimo, que la RLS no muestre `file_url` de modpacks inactivos.

## 4. "Robar" los mods propios que distribuís 🟡 (no tiene arreglo completo)

**Cómo:** instalando el modpack de forma normal. Los `.jar` quedan en `%APPDATA%\LKLauncher\instances\<modpack>\mods\` y se pueden copiar sin más.

**Qué consigue:** vuestros mods. **Ningún launcher puede impedirlo:** Minecraft necesita los `.jar` en disco para cargarlos.

**Qué sí podéis hacer:**
- Dejar la lógica valiosa **solo en el servidor**. Si un mod es server-side, no lo pongáis en el modpack del cliente.
- Ofuscar los jars del cliente (ProGuard) para que copiarlos o modificarlos cueste más.
- Ponerles una licencia clara, para poder reclamar si alguien los redistribuye.

## 5. Saltarse el anti-trampas del launcher 🟡 (diseño conocido)

**Cómo:** la clave HMAC que firma la lista de archivos está escrita en el código (`integrity.rs:28`). El repositorio es público en GitHub, así que cualquiera puede leerla. Con ella, un tramposo mete su mod, vuelve a firmar `instance.json` y el launcher le deja jugar.

**Qué consigue:** jugar con mods no permitidos. El propio código ya avisa de que esta protección solo sirve contra errores y tramposos poco dedicados.

**Arreglo real:** comprobarlo **en el servidor de Minecraft**.
- Forge y NeoForge ya rechazan clientes cuyos mods con canales de red no coinciden con los del servidor.
- Para el resto (minimapas, X-ray, etc.), usad un anticheat de servidor.
- No confiéis en el launcher para esto.

## 6. Dejar a todos sin poder instalar (abuso del proxy de CurseForge) 🟠 [sin confirmar]

**Cómo:**
1. El launcher pide la información de los mods a `curseforge-proxy` (`functions/v1/curseforge-proxy`), que usa vuestra API key de CurseForge.
2. Cualquiera con la anon key pública puede llamar a ese proxy en bucle.

**Qué consigue:**
- gastar vuestra cuota, o que CurseForge os limite o revoque la key;
- a partir de ahí, **nadie puede instalar ni actualizar**. Gracias al bloqueante 2, los jugadores verán "No se puede conectar con CurseForge" y no se les borrará nada, pero no podrán instalar.

**Arreglo:**
- Límite por IP y por usuario en el proxy: el mensaje de "límite de descargas" sugiere que ya hay algo, pero hay que revisarlo.
- Aceptar solo los endpoints que usa el launcher (`/v1/mods/files`) y cachear las respuestas.

## 7. Actualización falsa del launcher 🟠 (depende de cómo guardéis la clave)

**Cómo:** el auto-updater de Tauri solo instala actualizaciones firmadas con vuestra clave privada del updater. Si esa clave se filtra (un `.env` subido, un PC infectado o un secreto de GitHub Actions mal protegido), alguien puede publicar una "actualización" maliciosa.

**Qué consigue:** ejecutar código en el PC de todos los jugadores la próxima vez que abran el launcher.

**Arreglo:**
- Guardad la clave solo en GitHub Secrets, con contraseña, y con acceso restringido a quien publica releases.
- Activad 2FA obligatorio en la organización de GitHub.

---

## Qué ya está bien

- Las descargas de mods de CurseForge y Modrinth verifican el SHA1, y el ZIP del modpack verifica el SHA256. Si alguien manipula la red, no puede colar un archivo cambiado.
- La extracción del ZIP bloquea el *zip-slip* (rutas con `../`).
- El nuevo flujo para subir mods a mano solo acepta archivos idénticos al oficial de CurseForge y que de verdad fallaran en esa instalación (bloqueante 6).
- La clave `service_role` no aparece en ninguna parte del launcher.

## Orden recomendado antes de abrir

1. Ejecutar `docs/sql/01-revisar-seguridad.sql` y revisar los resultados (5 minutos).
2. Aplicar `docs/sql/02-proteger-users.sql` en una branch, probarlo y pasarlo a producción (escenario 1).
3. Revisar el código de `sync-discord-roles`, `delete-account` y `upload-modpack-file`: deben usar el JWT y `auth.identities` (escenarios 1 y 2).
4. Hacer privado el acceso a los ZIP (escenario 3).
5. Poner límites al proxy de CurseForge (escenario 6).
