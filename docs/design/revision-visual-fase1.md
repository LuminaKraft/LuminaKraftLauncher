# Revisión visual — Fase 1 (solo lectura)

Fecha: 2026-12-01 · Rama: `chore/mejoras-bloque-d` · Sin cambios de código.

## Cómo se revisó

- **En pantalla:** la parte web del launcher (`npm run dev`, puerto 1420) en el navegador integrado, con Supabase local. Se recorrieron Inicio, Explorar, detalle de modpack (sin instalar; pestañas Información, Capturas y Versiones), Mis Modpacks (vacío), Cuenta (sin sesión), Ajustes, Acerca de y la primera pantalla del asistente, a 1000×650 y 1600×900, y con el teclado (Tab).
- **Solo en el código:** lo que necesita Tauri (instalar, importar, lanzar, errores de instalación y del juego, actualización, límite de descargas, pasos 2–4 del asistente). Fuera de Tauri esas pantallas no arrancan, así que esos diálogos se revisaron leyendo el código.
- **Medidas:** un script que cuenta clases y colores en los 87 archivos `.ts/.tsx` de `src/` (sin tests) y comprueba que cada `t('clave')` existe en `es` y `en`.

Prioridad: 🔴 se ve roto · 🟠 incoherente · 🟢 detalle.

## 1. Comprobación del punto de partida

| Dato del prompt | Medido | Nota |
|---|---|---|
| `gray-*` ~800 | 813 | |
| `dark-*` ~520 | 523 | `dark` es una copia exacta de `slate` de Tailwind; `gray` es otro gris (más neutro). Se mezclan dos grises de distinto tono. |
| `blue-*` ~290 / `lumina-*` ~230 | 292 / 230 | `lumina` es una copia de `sky` de Tailwind; `blue` es otro azul. Hay dos azules de marca. |
| Morados/índigos | **60** (nuevo) | Degradados `blue→purple` en banners, cabecera del detalle y "Apóyanos": fuera de la marca. |
| Hex fijos 182 | 182 | `PlayerHeadLoader.tsx` 129, `AccountPage.tsx` **18** (no 15), `SettingsPage.tsx` **12** (nuevo), `App.tsx` 6, `ProfileOptionsModal.tsx` 5, `EditModpackForm.tsx` 4, `PublishModpackForm.tsx` 4, `AboutPage.tsx` 2 |
| Clases arbitrarias 25 | **86** contando todas (`w-[…]`, `text-[10px]`, `z-[…]`…) | |
| `style={{}}` 37 | 37 | |
| Radios | `rounded-lg` 277, `rounded-full` 129, `rounded` 68, `rounded-xl` 48, `rounded-md` 16, `rounded-2xl` 13, `rounded-sm` 2, `rounded-3xl` 2 | |
| `.btn-*`/`.card`/`.input-field` ~36 usos | 36 + 20 + 8 | 201 `<button>` en total. |
| 17 modales | **18** con `fixed inset-0` | Ninguno tiene `role="dialog"` ni `aria-modal`; solo 7 se cierran con Esc; solo el de Headless UI atrapa el foco. |
| z-index | `z-10`, `z-20`, `z-40`, `z-50`, `z-[60]`, `z-[100]`, `z-[9998]`, `z-[9999]`, `z-[10000]` | |
| 628 `dark:` | 628 | `index.html` pone `class="dark"` fijo, así que el `dark:` siempre gana y la clase "clara" de al lado es código muerto (p. ej. `text-gray-700 dark:text-gray-300`). No hay tema claro. |
| 3 `aria-*` | 3 | |
| Movimiento reducido: 1 uso | 0 clases `motion-reduce:`; solo la regla global de `App.css:40` | La regla global sí acorta animaciones y transiciones en todos los componentes; lo que falta revisar es que los efectos hechos con JS (`useAnimation`) también la respeten. |
| Fallos de importación (`v`, `Unknown`, "I") | Confirmados en el código: `Details/ModpackInfo.tsx:16` (`'Unknown'` fijo) y `:49` (`v{modpack.version}`) | |
| Textos sin traducir del prompt | Confirmados (`LauncherContext.tsx:1930` y `:1934`, `AccountPage.tsx:508/551/600/643`, toasts) | La lista real es mayor, ver §3. |
| `innerHTML` en `ModpackDetailsRefactored.tsx:313` | Confirmado | Además mete el nombre del modpack dentro del HTML sin escapar (ver 🔴 abajo). |

## 2. Problemas nuevos por pantalla

### Toda la app
- 🔴 **Claves de traducción que faltan y se ven tal cual.** 30 usos de `t()` con clave inexistente (lista en §3). Vistas en pantalla: `modpacks.screenshots.noScreenshots` (pestaña Capturas, vacía), `errors.failedToLoadStorageInfo` (toast en Ajustes) y `sidebar.pin` (tooltip y nombre accesible del botón de fijar barra lateral).
- 🔴 **Textos blancos sobre azul claro sin contraste suficiente.** Blanco sobre `lumina-500` = 2,77:1 (botón "Instalar" del detalle); sobre `lumina-600` = 4,10:1 (botones de las tarjetas, `.btn-primary`, item activo de la barra lateral). El mínimo AA para texto normal es 4,5:1.
- 🟠 **Grises apagados ilegibles.** Contraste sobre `dark-800`: `gray-500` 3,03 (83 usos), `dark-500` 3,07 (7), `gray-600` 1,94 (35). Sobre `dark-700` (tarjetas internas) hasta `gray-400`/`dark-400` bajan a 4,08/4,04. Sirven solo `gray-400`/`dark-400` sobre `dark-800/900`.
- 🟠 **Dos componentes `ConfirmDialog`** distintos: `components/ConfirmDialog.tsx` (lo usan `ModpackCard` y `ModpackActions`, fondo `bg-opacity-50` sin desenfoque) y `components/Common/ConfirmDialog.tsx` (6 sitios, con desenfoque). Además `DiscordAuth.tsx:182` y `MicrosoftAuth.tsx:84` usan el `confirm()` nativo del sistema.
- 🟠 **Toasts:** fondo `#1f2937` fijo en `App.tsx:438` (comentado como `dark-800`, pero es `gray-800`: otro tono). Arriba a la derecha tapan el botón de acción de la cabecera (visto en Mis Modpacks y Ajustes).
- 🟠 **Foco de teclado:** al tabular se ve el contorno por defecto del navegador, no el de la marca. `.focus-ring` existe en `App.css:104` pero casi no se usa (6 `focus-visible:`; 63 `focus:ring` que también salen al hacer clic). 15 `outline-none` quitan el contorno; `.input-field` solo cambia el color del borde.
- 🟠 **Elementos clicables que no son botones:** la tarjeta de modpack abre el detalle con un `<div onClick>` (`ModpackCard.tsx:443`): con teclado no se puede abrir el detalle.
- 🟠 **Tres sistemas de estilos:** Tailwind, `App.css` y `styled-components` (solo en `PlayerHeadLoader.tsx`, con `id="steve"`, `id="div1"`… repetidos si hay dos cabezas en pantalla). Los 129 hex son el pixel art de Steve: no son colores de interfaz y se pueden dejar fuera de la paleta.
- 🟠 **`@headlessui/react` ya está instalado** y solo lo usa `RateLimitDialog.tsx`. Su `Dialog` ya atrapa el foco, cierra con Esc y pone `aria-modal`: sirve de base para el `Modal` común sin meter librerías nuevas.
- 🟠 **Mayúsculas al estilo inglés en castellano:** "Volver a la Lista", "Capturas de Pantalla", "Jugadores Activos", "Requisitos del Sistema", "RAM Recomendada", "Importa Tu Primer Modpack". Es un fallo de los textos en `locales/es`.
- 🟠 **Patrón `t('clave') || 'texto en inglés'`** (`AccountPage.tsx:314/464/529/575/621`, `VersionsSection.tsx:50`, `MicrosoftAuth.tsx:99`): `t()` nunca devuelve vacío, así que la alternativa nunca se usa y oculta claves que faltan.
- 🟠 **El icono de Discord** está copiado a mano como SVG en 4 archivos (`PublishedModpacksPage.tsx:357` y `:507`, `SetupWizard.tsx:337`, `DiscordAuth.tsx:351`).
- 🟢 `user-select: none` en toda la página (`App.css:10`): el jugador no puede seleccionar ni copiar el texto de un error.
- 🟢 `.card:hover` levanta y da sombra a todas las tarjetas, también a las que no se pueden pulsar.
- 🟢 El aviso de error sale como toast con la clave cruda o en inglés cuando falla Tauri; fuera de este caso, conviene que el toast diga qué hacer.

### Barra lateral (`Layout/Sidebar.tsx`)
- 🔴 `sidebar.pin` / `sidebar.unpin` sin traducir (`:235`), y es el nombre accesible del botón.
- 🟠 El avatar (abre el menú de cuenta) es un botón sin nombre accesible.
- 🟢 "© 2025" fijo (`:215`, y `about.copyright` en los dos JSON). Estamos en 2026.
- 🟢 Mientras se pliega, el pie muestra "© 202…" y "Versi…" cortados durante la animación.

### Inicio (`Home/HomePage.tsx`)
- 🟠 Antes de cargar muestra "No hay modpacks destacados disponibles" y luego aparecen dos: el estado vacío sale en lugar de un esqueleto de carga.
- 🟠 A 1600 px las dos tarjetas ocupan media pantalla cada una (banner enorme). A 1000 px se ven bien.
- 🟢 La insignia "Nuevo" queda montada sobre el borde del banner.
- 🟢 Al cambiar de pantalla el contenido se queda en blanco un instante.

### Explorar (`Modpacks/PublishedModpacksPage.tsx`)
- 🟠 La barra lateral dice "Explorar" y la cabecera de la pantalla dice "Modpacks".
- 🟠 La cabecera fija con borde inferior no se parece a la de las demás pantallas (Inicio, Ajustes, Mis Modpacks usan título suelto).
- 🟠 El botón de recargar es solo un icono y no tiene nombre accesible.
- 🟢 El logo de sustitución es una "P" sobre degradado azul→morado (morado fuera de marca).

### Detalle de modpack (`ModpackDetailsRefactored.tsx`, `Details/*`)
- 🔴 `ModpackDetailsRefactored.tsx:313`: si falla el logo, mete con `innerHTML` un `<div>` con la inicial del nombre del modpack. Además de no ser JSX, inserta texto de la base de datos dentro de HTML sin escapar (los modpacks de la comunidad los publica cualquiera). **Arreglarlo toca un poco de lógica (estado "logo fallido")**: te lo dejo apuntado para decidir.
- 🔴 Pestaña Versiones (`Details/Sections/VersionsSection.tsx:173–178`): si faltan datos se ve "MINECRAFT" sin número y una insignia vacía (cuadradito). Visto en pantalla con los datos locales.
- 🔴 Pestaña Capturas: muestra `modpacks.screenshots.noScreenshots` (`ScreenshotsSection.tsx:22`).
- 🔴 Pasos de instalación sin traducir: `modpacks.steps.*` (8 claves, `Details/ModpackActions.tsx:270–277`). En pantalla saldría el nombre de la clave mientras se instala.
- 🟠 El botón "Instalar" del detalle es `lumina-500` y el de la tarjeta `lumina-600`: dos azules para la misma acción, y el del detalle es el de peor contraste.
- 🟢 Versión: en Instalación pone "v1.0.0" y en Versiones "1.0.0".
- 🟢 A 1600 px la insignia "Nuevo" queda en la esquina, lejos del título.

### Mis Modpacks (`Modpacks/MyModpacksPage.tsx`)
- 🟠 El estado vacío dice "Importa un modpack de CurseForge" pero también se importan `.mrpack` de Modrinth.
- 🟠 Modal de importar con `z-[9998]` (`:1003` aprox.), por encima de casi todo, sin `role` ni Esc.
- 🟠 Toasts en inglés: `'Failed to open file dialog'` (`:499`), `'Failed to validate modpack'` (`:548`, y `hooks/useModpackValidation.ts:72`).

### Cuenta (`Account/AccountPage.tsx`)
- 🔴 El título de la pantalla es "Account" fijo en inglés (`:411`).
- 🟠 Ancho distinto al resto: `max-w-4xl` centrado (`:357`, `:391`), mientras Inicio y Mis Modpacks usan `max-w-7xl` alineado a la izquierda. Al cambiar de pantalla el título salta de sitio.
- 🟠 "Registrarse" es un texto sin aspecto de botón al lado de "Iniciar sesión" (`:681`).
- 🟠 Toasts en inglés: `:291`, `:330` (`Failed to unlink ${provider} account`), `:344` (`Account deleted successfully`), `:347`, `:351`.
- 🟠 18 hex fijos (colores de Microsoft/Discord/Google… y otros).

### Ajustes (`Settings/*`)
- 🔴 Toast `errors.failedToLoadStorageInfo` sin traducir (`MetaStorageSettings.tsx:31`).
- 🟠 "Loading..." fijo en inglés (`MetaStorageSettings.tsx:48`) y valor por defecto `'Loading...'` en `Common/LoadingModal.tsx:15`.
- 🟠 Claves que faltan: `auth.confirmSignOutMicrosoft`, `auth.signOutFailed` (las dos lenguas); `auth.signInMicrosoft`, `auth.authenticated`, `auth.confirmUnlinkDiscord`, `auth.discordUnlinked`, `auth.discordUnlinkFailed` (falta en es); `settings.edit` (las dos, `ProfileEditor.tsx:150`).
- 🟠 Textos fijos: `placeholder="Display Name"` y `alt="Profile"` (`ProfileEditor.tsx:122` y `:98`); toast en castellano fijo en `DiscordAuth.tsx:67`.
- 🟠 Nombres técnicos para el jugador: "Estado del Backend", "Almacenamiento Meta", "Máximas escrituras concurrentes", "E/S".
- 🟢 12 hex fijos en `SettingsPage.tsx`.

### Acerca de (`About/AboutPage.tsx`)
- 🔴 Versión fija `"0.0.9-alpha.2"` (`:10`) mientras la barra lateral dice 0.1.10. `release.js` no actualiza este archivo.
- 🟢 Tarjeta "Apóyanos" con degradado morado; "© 2025".

### Asistente de primer inicio (`Onboarding/SetupWizard.tsx`)
- 🟠 Estilo propio que no comparte nada con el resto: botones blancos con texto oscuro (`:154`, `:267`, `:305`, `:326`), `rounded-full`/`xl`/`2xl` mezclados, azul de Microsoft `#00A4EF` fijo (`:179`).
- 🟠 Botón "atrás" de solo icono sin nombre accesible (`:385`); los puntos de progreso (`:401–405`) no dicen en qué paso estás.
- 🟢 `z-[60]`, fuera de cualquier escala.

### Formularios de publicar/editar (`PublishModpackForm.tsx`, `EditModpackForm.tsx`)
- 🟠 Textos fijos en inglés: "Custom…" en tablas (`Edit:1503`, `Publish:1369`), placeholders `e.g. …` (`Edit:1544`, `Publish:1405`, `:1663`), y 10 toasts (`Edit:244/660/674/682/692/1173`, `Publish:545/804/806`). Clave que falta: `publishModpack.messages.failedCreateZip` (`Edit:488`).
- 🟠 Clases "claras" muertas (`text-gray-700 dark:text-gray-300`): pistas de un tema claro que no existe.
- 🟢 `PublishedModpacksPage.tsx`: 5 claves `publishedModpacks.auth.*` faltan en es (`:345`, `:379`, `:415–424`).

### Diálogos (revisados en el código)
| Archivo | Esc | z-index | Fondo |
|---|---|---|---|
| `App.tsx` (pantalla de error) | no | 50 | negro/60 + blur |
| `Common/ConfirmDialog.tsx` | sí | 50 | negro/60 + blur |
| `ConfirmDialog.tsx` (el otro) | sí | 50 | negro 50 % sin blur |
| `Common/LoadingModal.tsx` | no | 50 | negro/60 + blur |
| `FailedModsDialog.tsx` | no | 50 | negro/60 + blur |
| `KnownErrorModal.tsx` | sí | 50 | negro/70 + blur |
| `UnknownErrorModal.tsx` | sí | 50 | negro/70 + blur |
| `Details/ModpackScreenshotGallery.tsx` | sí | 9999/10000 | negro/40–50 + blur-md |
| `IntegrityErrorModal.tsx` | sí | 100 | negro/60 + blur-md |
| `ModpackValidationDialog.tsx` | no | 50 | negro/60 + blur |
| `MyModpacksPage.tsx` (importar) | no | 9998 | negro/60 + blur |
| `ProfileOptionsModal.tsx` | no | 100 | negro/50–60 + blur |
| `PublishModpackForm.tsx` | no | 50 | negro/60 + blur |
| `Onboarding/SetupWizard.tsx` | no | 60 | blur-md |
| `RateLimitDialog.tsx` (Headless UI) | sí (de serie) | 50 | negro/80 + blur |
| `UpdateDialog.tsx` | no | 50 | negro 50 % sin blur |
| `UsernameRequiredDialog.tsx` | no | 9999 | negro/80 + blur |

- 🟠 La pantalla de error de conexión (`App.tsx:329–335`) tiene "Error de Conexión" y "Reintentar" fijos en castellano y enseña el error técnico crudo (`{error}`).
- 🟠 La galería (`z-[10000]`) y `UsernameRequiredDialog` (`z-[9999]`) quedan por encima de los toasts, así que un aviso abierto con ellos no se ve.

## 3. Claves de traducción que faltan (30)

Falta en las dos lenguas: `sidebar.pin`, `sidebar.unpin`, `modpacks.steps.{downloadingManifest, processingManifest, downloadingMods, downloadingOverrides, extractingOverrides, installingModloader, finalizing, complete}`, `modpacks.screenshots.noScreenshots`, `publishModpack.messages.failedCreateZip`, `profileOptions.images`, `errors.failedToLoadStorageInfo`, `auth.confirmSignOutMicrosoft`, `auth.signOutFailed`, `settings.edit`, `errors.downloadCorrupt`, `modpacks.updateFailed`.

Falta solo en es: `auth.signInMicrosoft`, `auth.authenticated`, `auth.confirmUnlinkDiscord`, `auth.discordUnlinked`, `auth.discordUnlinkFailed`, `publishedModpacks.auth.joinServer.{descriptionCta, refreshButton}`, `publishedModpacks.auth.communityComingSoon.{title, description, descriptionPartners}`.

(Algunas llevan un texto por defecto en el código, p. ej. `errors.downloadCorrupt` → "Descarga Corrupta" en castellano, que también vería un jugador en inglés.)

## 4. Apuntado aparte: toca lógica (pendiente de tu decisión)

1. `innerHTML` del logo (`ModpackDetailsRefactored.tsx:313`): pasar a JSX necesita un estado "logo fallido".
2. Versión vacía y `Unknown` durante la importación (`ModpackInfo.tsx`, `LauncherContext.tsx:1930–1934`): ocultar el dato si no existe es visual; sacar el nombre real del modpack durante la importación es lógica.
3. Traducir errores técnicos (ZIP corrupto, etc.) a mensajes para el jugador: hace falta una función que reconozca el error. Es poco código pero no es solo aspecto.
4. Versión fija en `AboutPage.tsx:10`: lo correcto es leerla del mismo sitio que la barra lateral o añadir el archivo a `release.js`.
5. Estado vacío de Inicio antes de cargar: mostrar un esqueleto necesita saber si "está cargando".

## 5. Lo que no se pudo ver en pantalla

Instalando, instalado, con error, importación en curso, cierre del juego con error, actualización disponible, límite de descargas y pasos 2–4 del asistente: necesitan la app de escritorio (`npm run tauri:dev-stable`) y un `.mrpack`. Para capturas de "antes" de esas pantallas habrá que abrir la app de escritorio.
