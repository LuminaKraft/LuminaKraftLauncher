# LuminaKraft Launcher — Privacy Policy

*Última versión en español más abajo / Spanish version below.*

**Last updated:** December 1, 2026

LuminaKraft Launcher ("the launcher") is a free, open-source (GPL-3.0) Minecraft launcher. This policy explains what
information the launcher and the LuminaKraft account service handle, why, and what your choices are.

**Who is responsible:** LuminaKraft, contact: info@luminakraft.com.

The launcher's source code is public at https://github.com/LuminaKraft/LuminaKraftLauncher, so everything described
here can be checked in the code.

## 1. What the launcher does without an account

You can install and play modpacks without a LuminaKraft account. In that case:

- **Everything stays on your computer**: your instances, worlds, settings and modpack files are stored locally.
- **Downloads** are requested directly from the services that host the files: Mojang (Minecraft files), the Java
  runtime provider (Adoptium/Temurin), CurseForge and Modrinth (modpack files) and the launcher's own storage
  (Cloudflare R2) for modpacks published on LuminaKraft. These services see your IP address and the files you request,
  as any website or download does.
- **Update checks** read a public file from GitHub to see whether a new launcher version exists.
- **Anonymous download counter**: when you download a modpack from the LuminaKraft catalog, the launcher can record
  that the download happened together with the modpack and a random identifier generated on your computer
  (not linked to your name or email). It is used to show download counts.

## 2. If you sign in

Signing in is optional and is needed only for community features (for example publishing modpacks). You can sign in
with **Microsoft** (Minecraft account) and/or **Discord**. Sign-in happens on https://luminakraft.com, which hands
a session to the launcher.

Depending on what you link, the LuminaKraft service stores:

- **From Microsoft/Minecraft**: your Microsoft account identifier, your Minecraft username and UUID (and previous
  usernames), and whether your Minecraft account is verified.
- **From Discord**: your Discord user ID, username, display name and avatar, whether you are a member of the
  LuminaKraft Discord server and your roles there (used to grant partner or community permissions). Roles are
  refreshed periodically.
- **Account data**: an internal user ID, your email address if the sign-in provider shares it, your display name,
  your account role and status, and creation/update dates.
- **Content you create**: modpacks you publish, their versions, images, descriptions and collaborators, and reviews
  you write.

The launcher also keeps your **Microsoft session tokens** to launch Minecraft. They are stored in your operating
system's credential store (Windows Credential Manager, macOS Keychain, or the Linux Secret Service), not in plain
text. If no credential store is available, they are kept in the app's local storage on your computer.

## 3. Why we use this information

- To let you sign in, play online with your own Minecraft account, and use community features.
- To grant the permissions that match your role (for example publishing or partner access).
- To show download counts and ratings, and to keep the service secure and prevent abuse (rate limits, integrity checks).
- To fix problems you ask us to look at.

We do **not** sell your data, and the launcher contains **no advertising** and **no third-party analytics or tracking
SDKs**.

## 3.1 Optional features that send data

- **Share log**: if you press "Share log", the launcher uploads your game log to the public service **mclo.gs** and
  gives you a link. **Before it leaves your computer**, the launcher removes session tokens, IP addresses, email
  addresses and your operating-system user name, and shows you how many items were hidden. Anyone with the link can
  read the log, so share it only where you intend to (for example, the support channel).
- **Discord Rich Presence**: if Discord is open on your computer, the launcher can show "Playing LuminaKraft" and the
  modpack name on your Discord profile. This works locally through your Discord app; you can turn Discord activity
  display off in Discord.

## 4. Who processes the data

LuminaKraft uses these providers to operate the service:

- **Supabase** — database, authentication and server functions for the account service.
- **Cloudflare** — website hosting/CDN and file storage (R2) for modpacks and images. The LuminaKraft website uses no analytics or
  advertising trackers; its only cookie remembers your language choice. To display, the website loads fonts and icons
  (Google Fonts, cdnjs), player avatars (mc-heads.net) and, on some pages, content from PayPal (donation button) and
  TikTok (embedded video); those services can see your IP address.
- **Microsoft / Mojang** and **Discord** — sign-in providers and sources of the profile data listed above.
- **CurseForge and Modrinth** — modpack files and metadata. Requests for CurseForge data go through LuminaKraft's
  server so that the launcher does not need to hold an API key; those requests contain the file IDs you are installing
  and your session so rate limits can be applied.
- **mclo.gs** — only if you use "Share log".
- **GitHub** — launcher releases and update files.

Each provider has its own privacy policy. We share data with them only as needed to run the service.

## 5. How long we keep it

Account data is kept while your account exists. Download counter entries are kept as aggregate statistics. Logs that
you upload to mclo.gs are governed by that service. When you delete your account (see below), your profile data is
removed from the service, except what we must keep to prevent abuse or comply with the law.

## 6. Your choices and rights

- **Use the launcher without an account.** Most features work offline.
- **Unlink or delete**: ask us to delete your account and associated data, or to correct it, by writing to
  info@luminakraft.com. Depending on where you live (for example in the European Union or United Kingdom) you may also have
  rights to access, port, restrict or object to the processing of your data, and to complain to your data protection
  authority.
- **Remove local data**: uninstalling the launcher and deleting its data folder removes everything stored on your computer.
- **Revoke access**: you can remove the LuminaKraft application from your Microsoft and Discord account settings at any time.

## 7. Security

Connections to the service use HTTPS. Session tokens are kept in your operating system's credential store when
available, and modpack files can be verified with checksums. No system is perfectly secure, but we aim to limit what
we collect and protect what we hold.

## 8. Children

The launcher is not directed to children under 13 (or the minimum age in your country). Do not use community features
if you are under that age; contact us if you believe a child has given us personal data.

## 9. Changes

If we change this policy, we will update the date above and, for important changes, tell you in the launcher or on
the website.

## 10. Contact

info@luminakraft.com — or open an issue at https://github.com/LuminaKraft/LuminaKraftLauncher/issues.

## 11. Code signing policy

Windows installers are signed with a certificate from the **SignPath Foundation**. Free code signing provided by
[SignPath.io](https://signpath.io), certificate by [SignPath Foundation](https://signpath.org). Only releases built
by this repository's GitHub Actions workflow from tagged commits are signed.

---

# Launcher de LuminaKraft — Política de privacidad (español)

**Última actualización:** 1 de diciembre de 2026

LuminaKraft Launcher ("el launcher") es un launcher de Minecraft gratuito y de código abierto (GPL-3.0). Esta política
explica qué información tratan el launcher y el servicio de cuentas de LuminaKraft, para qué y qué puedes decidir.

**Responsable:** LuminaKraft, contacto: info@luminakraft.com.

El código fuente es público en https://github.com/LuminaKraft/LuminaKraftLauncher, así que todo lo descrito aquí se
puede comprobar en el código.

## 1. Qué hace el launcher sin cuenta

Puedes instalar y jugar modpacks sin cuenta de LuminaKraft. En ese caso:

- **Todo queda en tu ordenador**: instancias, mundos, ajustes y archivos de los modpacks se guardan localmente.
- **Las descargas** se piden directamente a los servicios que alojan los archivos: Mojang (archivos de Minecraft), el
  proveedor de Java (Adoptium/Temurin), CurseForge y Modrinth (modpacks) y el almacenamiento propio del launcher
  (Cloudflare R2) para los modpacks publicados en LuminaKraft. Esos servicios ven tu IP y los archivos que pides,
  como cualquier descarga.
- **La comprobación de actualizaciones** lee un archivo público de GitHub para saber si hay una versión nueva.
- **Contador anónimo de descargas**: al descargar un modpack del catálogo de LuminaKraft, el launcher puede registrar
  que se hizo la descarga junto con el modpack y un identificador aleatorio generado en tu ordenador (no está
  vinculado a tu nombre ni correo). Sirve para mostrar el número de descargas.

## 2. Si inicias sesión

Iniciar sesión es opcional y solo hace falta para funciones de la comunidad (por ejemplo, publicar modpacks). Puedes
entrar con **Microsoft** (cuenta de Minecraft) y/o **Discord**. El inicio de sesión se hace en https://luminakraft.com,
que entrega una sesión al launcher.

Según lo que vincules, el servicio de LuminaKraft guarda:

- **De Microsoft/Minecraft**: el identificador de tu cuenta de Microsoft, tu nombre de usuario y UUID de Minecraft
  (y nombres anteriores) y si tu cuenta de Minecraft está verificada.
- **De Discord**: tu ID de usuario, nombre de usuario, nombre visible y avatar, si eres miembro del servidor de
  Discord de LuminaKraft y tus roles allí (para dar permisos de partner o comunidad). Los roles se actualizan
  periódicamente.
- **Datos de cuenta**: un ID interno, tu correo si el proveedor lo comparte, tu nombre visible, tu rol y estado de
  cuenta y las fechas de creación/actualización.
- **Contenido que creas**: modpacks que publicas, sus versiones, imágenes, descripciones y colaboradores, y reseñas.

El launcher guarda además tus **tokens de sesión de Microsoft** para iniciar Minecraft, en el almacén de credenciales
de tu sistema (Administrador de credenciales de Windows, Llavero de macOS o Secret Service de Linux), no en texto
plano. Si no hay almacén de credenciales, se guardan en el almacenamiento local de la aplicación en tu ordenador.

## 3. Para qué usamos la información

- Para que puedas iniciar sesión, jugar online con tu cuenta de Minecraft y usar funciones de la comunidad.
- Para dar los permisos que corresponden a tu rol (por ejemplo, publicar o acceso de partner).
- Para mostrar descargas y valoraciones y mantener el servicio seguro y evitar abusos (límites de uso, comprobaciones
  de integridad).
- Para resolver problemas que nos pidas revisar.

**No vendemos tus datos**, y el launcher **no tiene publicidad** ni **SDK de analítica o seguimiento de terceros**.

## 3.1 Funciones opcionales que envían datos

- **Compartir log**: si pulsas "Compartir log", el launcher sube el registro del juego al servicio público
  **mclo.gs** y te da un enlace. **Antes de salir de tu ordenador**, el launcher elimina tokens de sesión, direcciones
  IP, correos y el nombre de usuario de tu sistema operativo, y te muestra cuántos elementos ocultó. Cualquiera con el
  enlace puede leer el log: compártelo solo donde quieras (por ejemplo, el canal de soporte).
- **Discord Rich Presence**: si Discord está abierto, el launcher puede mostrar "Jugando a LuminaKraft" y el nombre del
  modpack en tu perfil de Discord. Funciona en local a través de tu app de Discord y puedes desactivarlo en Discord.

## 4. Quién trata los datos

LuminaKraft usa estos proveedores para operar el servicio:

- **Supabase** — base de datos, autenticación y funciones de servidor del servicio de cuentas.
- **Cloudflare** — alojamiento/CDN de la web y almacenamiento (R2) de modpacks e imágenes. La web de LuminaKraft no usa analítica ni
  rastreadores publicitarios; su única cookie recuerda tu idioma. Para mostrarse, la web carga fuentes e iconos (Google
  Fonts, cdnjs), avatares de jugadores (mc-heads.net) y, en algunas páginas, contenido de PayPal (botón de donación) y
  TikTok (vídeo incrustado); esos servicios pueden ver tu IP.
- **Microsoft / Mojang** y **Discord** — proveedores de inicio de sesión y origen de los datos de perfil indicados.
- **CurseForge y Modrinth** — archivos y datos de los modpacks. Las peticiones de CurseForge pasan por el servidor de
  LuminaKraft para que el launcher no lleve una clave de API; incluyen los IDs de archivo que instalas y tu sesión
  para aplicar límites de uso.
- **mclo.gs** — solo si usas "Compartir log".
- **GitHub** — versiones del launcher y archivos de actualización.

Cada proveedor tiene su propia política de privacidad. Solo compartimos datos con ellos lo necesario para operar el servicio.

## 5. Cuánto tiempo los conservamos

Los datos de cuenta se conservan mientras exista tu cuenta. Las entradas del contador de descargas se guardan como
estadística agregada. Los logs que subas a mclo.gs los rige ese servicio. Si eliminas tu cuenta (ver abajo), se borran
tus datos de perfil del servicio, salvo lo que debamos conservar para evitar abusos o cumplir la ley.

## 6. Tus opciones y derechos

- **Usar el launcher sin cuenta.** La mayoría de funciones van sin conexión a la cuenta.
- **Eliminar o corregir**: pídenos que borremos tu cuenta y datos asociados, o que los corrijamos, escribiendo a
  info@luminakraft.com. Según dónde vivas (por ejemplo la Unión Europea o el Reino Unido) puedes tener también derechos
  de acceso, portabilidad, limitación u oposición, y a reclamar ante tu autoridad de protección de datos.
- **Borrar datos locales**: desinstalar el launcher y borrar su carpeta de datos elimina todo lo guardado en tu ordenador.
- **Revocar acceso**: puedes quitar la aplicación de LuminaKraft en los ajustes de tu cuenta de Microsoft y de Discord.

## 7. Seguridad

Las conexiones al servicio usan HTTPS. Los tokens de sesión se guardan en el almacén de credenciales del sistema
cuando existe y los archivos de modpacks se pueden verificar con sumas de comprobación. Ningún sistema es perfecto,
pero intentamos recoger lo mínimo y proteger lo que guardamos.

## 8. Menores

El launcher no está dirigido a menores de 13 años (o la edad mínima de tu país). No uses las funciones de comunidad
si eres menor; escríbenos si crees que un menor nos ha dado datos personales.

## 9. Cambios

Si cambiamos esta política, actualizaremos la fecha y, en cambios importantes, lo avisaremos en el launcher o en la web.

## 10. Contacto

info@luminakraft.com — o abre una incidencia en https://github.com/LuminaKraft/LuminaKraftLauncher/issues.

## 11. Política de firma de código

Los instaladores de Windows se firman con un certificado de **SignPath Foundation**. Firma de código gratuita
proporcionada por [SignPath.io](https://signpath.io), certificado de [SignPath Foundation](https://signpath.org). Solo se
firman las versiones compiladas por el workflow de GitHub Actions de este repositorio a partir de commits con tag.
