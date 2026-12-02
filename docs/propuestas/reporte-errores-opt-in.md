# Propuesta: reporte de errores opt-in (sin implementar)

## Problema

Hoy solo nos enteramos de un fallo si el jugador escribe. Java, antivirus, rutas con
caracteres raros o discos llenos fallan en máquinas que no tenemos. Existe «Compartir log»
(sube un log redactado a mclo.gs), pero es manual y lo decide el jugador caso a caso.

## Lo que `PRIVACY.md` ya promete (restricciones de diseño)

- «**No third-party analytics or tracking SDKs**» (§3). Descarta Sentry, PostHog, Firebase,
  etc. Usar uno exigiría cambiar la política **y** es lo que los jugadores esperan que no ocurra.
- Lo opcional vive en §3.1 («Optional features that send data»): nombra qué se envía, a quién y
  que el jugador lo controla. Un reporte de errores iría ahí.
- Procesadores listados (§4): Supabase, Cloudflare, mclo.gs, etc. Un destino nuevo habría que añadirlo.
- Hay un precedente de diseño ya aprobado: el **aviso de VirusTotal** (no se envía nada hasta
  aceptar el aviso) y la **vista previa de «Compartir log»** (el jugador ve qué se oculta antes de subir).

## Opciones

| Opción | Qué es | Pros | Contras |
|---|---|---|---|
| **A. Reporte manual mejorado** (recomendada para empezar) | Cuando salta un error conocido o desconocido (`KnownErrorModal` / `UnknownErrorModal`), botón «Enviar informe»: abre una vista previa y el jugador confirma | Sin cambios de política: encaja con «Compartir log» (§3.1). Cero envíos sin acción del jugador. | Solo llega quien pulsa. |
| **B. Opt-in permanente** | Ajuste «Enviar informes de fallos automáticamente» (apagado por defecto) | Más cobertura | Hay que nombrarlo en PRIVACY §3.1, un destino nuevo y un aviso de primer uso. |
| **C. SDK de terceros** | Sentry u otro | Poco trabajo | Choca con §3 («no third-party analytics or tracking SDKs»). **Descartada.** |

## Diseño recomendado: A, con salida hacia B más adelante

### Qué se envía (mínimo, un solo evento)
- Versión del launcher, SO y arquitectura, versión de Java usada, RAM asignada.
- Código del error (`knownErrors.ts` ya clasifica) y `modpack_id` + versión.
- Las últimas ~200 líneas del log, **pasadas por `share_log::redact`** (quita tokens, IPs, correos
  y el nombre de usuario del SO; ya cuenta qué ocultó).
- Nunca: nombre de usuario de Minecraft/UUID salvo que el jugador lo mantenga en el log
  (hoy se conservan, «support needs them»; en el informe automático conviene **quitarlos**),
  rutas completas, ajustes, tokens, lista de mods.

### Dónde va
Una tabla `error_reports` en **el Supabase que ya está en la política** (§4), con una edge
function `submit-error-report` que valide tamaño y limite por IP, sin guardar la IP.
**Esto vive en el repo Backend**, no en este (CLAUDE.md): migración + función + política RLS de
solo-insert. Retención corta (30 días) y mención en §5.

Alternativa sin backend nuevo: reutilizar mclo.gs y que el informe sea un enlace que el jugador
pega en Discord. Es la opción A mínima y no toca servidor.

### Cómo lo ve el jugador
1. Tras un error aparece «Enviar informe» (no se marca solo).
2. Vista previa con el texto exacto, el contador de elementos ocultos y un interruptor «incluir log».
3. Botón «Enviar» → recibe un identificador corto («Informe #A7K2») para citar en soporte.
4. Primera vez: aviso como el de VirusTotal con enlace a la política (la página de privacidad ya está enlazada desde ese aviso).

### Cambios en `PRIVACY.md` (en es y en en)
- §3.1: nueva viñeta «**Error report**: if you press "Send report" …, enviamos X, a Supabase,
  redactado, retención 30 días».
- §5: añadir la retención.
- §3: la frase «no third-party analytics or tracking SDKs» **sigue siendo verdad** con A y B; no tocarla.

## Qué no hacer
- No enviar nada por defecto, ni en segundo plano, ni al arrancar.
- No agrupar en un identificador estable por máquina (sería seguimiento). Sin ID de dispositivo.
- No reutilizar el contador anónimo de descargas como canal de errores.

## Trabajo estimado

1. Backend: tabla + edge function + RLS + `seed`/tests (repo Backend) — 1 día.
2. Launcher: comando Rust `build_error_report` (reusa `redact`), botón y vista previa en
   `KnownErrorModal`/`UnknownErrorModal`, aviso de primer uso, claves i18n es/en — 1-2 días.
3. `PRIVACY.md` es/en y entrada en CHANGELOG — 1 h.
4. Tests: redacción del informe (que nunca contenga el nombre del SO ni tokens) — con los
   mismos fixtures de `share_log`.

## Decisión que necesito de ti

¿A con mclo.gs (sin servidor nuevo) o A con tabla en Supabase? Lo segundo da cifras agregadas
(qué error es más frecuente) pero obliga a tocar el Backend y la política.
