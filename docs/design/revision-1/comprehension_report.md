# Etapa 6 · Prueba de comprensión

Documento: `docs/design/diseno-visual.md`. Especificación: líneas 1–897. Implementación: líneas 898–1211.
Revisor: `egm-comprehension`. Solo leyó el documento: no recibió contexto extra ni ninguna norma de revisión.

## Qué propone

El documento quiere unificar el aspecto del launcher sin cambiar lo que hace. Propone tres cosas:

- **Una paleta con nombres por función** (`bg-surface`, `text-fg-muted`…), basada en el gris azulado `slate`, y escalas cerradas de radios, sombras y capas.
- **Ocho componentes comunes** en `src/components/Common/`: `Button`, `IconButton`, `Modal` sobre Headless UI, `Card`, `Badge`, `EmptyState`, `ErrorMessage` y `PageHeader`, más un `ConfirmDialog` único.
- **Una lista de arreglos por pantalla**, con códigos `A-xx`.

Además completa las traducciones `es`/`en`, lleva los errores de importación al sistema de errores conocidos que ya existe y busca el nivel WCAG 2.1 AA. Los cambios que tocan lógica (`L-xx`) van aparte y necesitan permiso uno a uno. Todo se hace por fases (0 a 9), de la pantalla más vista a la menos vista. Un script con "línea base" impide que suban los usos de colores o textos prohibidos; la meta es dejarlo a cero en la fase 9.

## Cómo funciona el sistema actual, según este documento

Es una app de escritorio con Tauri, React, TypeScript y Tailwind, siempre en tema oscuro.

- **Colores:** conviven dos grises (`gray` y `dark`, que es una copia de `slate`), dos azules (`lumina` y `blue`), colores hex escritos a mano y variantes `dark:` cuyo lado claro nunca se ve.
- **Ventanas emergentes:** hay 18, cada una hecha a su manera, con capas de `z-50` a `z-[10000]`, dos `ConfirmDialog` y dos `confirm()` del sistema.
- **Traducciones:** viven en `src/locales/{es,en}/common.json`. Faltan claves y hay textos fijos en inglés o en castellano.
- **Errores:** los de instalación ya pasan por `utils/knownErrors.ts`, que usa patrones de una lista remota con copia local, y abren `KnownErrorModal`. La importación de ZIP no pasa por ahí y muestra el error en crudo en un toast.
- **Animaciones:** las de CSS respetan "reducir movimiento"; las hechas con JS (`AnimationContext`) no.

## Hallazgos

Sin bloqueantes: el revisor pudo resumir todas las secciones. Las secciones 7 a 9 se entienden; sus problemas son de coherencia con las secciones 1 a 6.

| # | Severidad | Dónde | Problema |
|---|---|---|---|
| K-1 | Major | O4 frente a §8.2 y §8.5 (l. 66–69, 1041–1054, 1110, 994) | O4 pide "0 textos visibles fijos en JSX" y dice que el script lo confirma, pero ninguna regla del script detecta texto fijo en JSX. |
| K-2 | Major | l. 37–40, 64–65, 540, 644, 1111 | Las "18 ventanas emergentes" solo están listadas en otro documento. La fase 7 nombra unas 9 y A-61 otra, y A-121 habla de "las 17 restantes" sin decir cuál falta. No se puede saber si O3 se cumple. Lo mismo con A-110 ("ver revisión §2"). |
| K-3 | Major | l. 172, 177–180 frente a 340–341 | El hueco del anillo de foco se contradice: §2.2 dice "color del fondo de detrás", pero `.focus-ring` fija `ring-offset-app`. Si el hueco es fijo, los contrastes calculados no valen. |
| K-4 | Major | §5.4 paso 2 (l. 781–784), R2 (l. 119–124) | Error de importación que el sistema no reconoce: el documento pide un toast con "Ver detalles" de `ErrorMessage`, pero `ErrorMessage` no va dentro de un toast. R2 promete "se cierra con Esc", y eso solo pasa si el error se reconoce. |
| K-5 | Major | l. 368–372, 656, 914–915, 986 | Botones dentro de un `<form>`: no queda claro si migrarlos es un refactor o un L-07 que necesita permiso. L-07 solo aparece en la fase 8e, pero también hay formularios en Ajustes, Cuenta y el asistente. |
| K-6 | Major | l. 6, 28, 523 frente a 940; l. 105 y 664 | "Fase 1" tiene dos significados: la revisión anterior y el paso de tokens del plan. "Fase 0 del plan" y "primera fase del plan" nombran lo mismo. |
| K-7 | Major | l. 646, 914, 920, 973 | ¿Quién es "tú"? §1 habla del "permiso explícito del autor" y §4.13 y §7 de "tu permiso". El documento no dice a quién va dirigido, y quién da el permiso es la puerta de todos los `L-xx`. |
| K-8 | Nit | l. 362 | El hover de `success` (green-800) no es un token, y O1 exige que todo color salga de los tokens. |
| K-9 | Nit | l. 317, 491, 673 | "El prompt" se cita sin definirlo ni enlazarlo. |
| K-10 | Nit | l. 541 | Los 64 px de A-06 no se pueden comprobar: §3.11 no define el alto de `PageHeader`. Tampoco se dice qué cabecera tapan hoy los toasts. |
| K-11 | Nit | l. 367, 407, 875, 654, 1099, 4, 1006, 1117 | Se dan por conocidos sin definirlos: el "modo de bajo consumo", el ajuste "Habilitar animaciones", `release.js`, `npm run tauri:dev-stable` y los comandos `/egm:…`. |
| K-12 | Nit | l. 564 | A-32 es vago: no dice qué animación es ni quién decide si se acorta o se quita. Quitarla podría chocar con "solo se revisan las que hay" (l. 96). |
| K-13 | Nit | l. 101–103, 662–663, 933 | Las tres listas de pantallas sin ver no coinciden. |
| K-14 | Nit | l. 56–57 frente a 1038 | El script no mira `.css`, así que nada impide que `gray-*`/`blue-*` vuelvan a `App.css`. |
