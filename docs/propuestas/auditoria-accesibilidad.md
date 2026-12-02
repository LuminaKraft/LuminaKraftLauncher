# Auditoría de accesibilidad (propuesta, sin cambios de código)

Alcance: Sidebar, menú de cuenta, modales y formularios de modpacks (publicar, editar,
opciones de perfil) y Ajustes. Método: lectura del código, búsquedas con `grep`, un script
heurístico para controles sin etiqueta y cálculo de contraste WCAG con los tokens de
`tailwind.config.js`.

**No verificado:** no he usado lector de pantalla ni axe sobre la app corriendo, así que lo
que sigue es lo que se ve en el código. Los recuentos del script son heurísticos (pueden
sobrar o faltar algunos).

## Lo que ya está bien (no tocar)

- `:focus-visible` global con contorno de marca (`App.css:49`) y `prefers-reduced-motion` global.
- `Modal` (`Common/Modal.tsx`) sobre Headless UI: trampa de foco, foco de vuelta, `aria-modal`,
  título accesible, Esc/X/clic fuera configurables. Lo usan una docena de diálogos (ConfirmDialog, UpdateDialog, KnownErrorModal…).
- `IconButton` exige una etiqueta; el avatar del Sidebar es `role="button"` con teclado y
  `aria-expanded`; los ítems de navegación llevan `aria-current`.
- Ninguna `<img>` sin `alt`; `<html lang>` se mantiene con test (`htmlLang.test.ts`).
- Tokens con contraste revisado: texto atenuado sobre fondo de app 6.96:1 y sobre superficie
  5.71:1; blanco sobre botón primario 5.93:1, peligro 4.83:1, éxito 5.02:1.

## Prioridad 1: bloquean el uso con teclado o lector

| # | Problema | Dónde | Arreglo propuesto |
|---|---|---|---|
| 1 | **Etiquetas no asociadas a su campo.** Hay `<label>` hermano sin `htmlFor`/`id`: el lector no anuncia el campo y el clic en la etiqueta no lo enfoca. EditModpackForm tiene 24 `<label>` y 1 `htmlFor`; PublishModpackForm 17 y 1. El script marca ~55 controles. | `EditModpackForm` (~25), `PublishModpackForm` (~18), `ProfileOptionsModal` (5), `SettingsPage` (5), `DroppedFilesPanel`, `LogsSection` (búsqueda), `PathAutocompleteInput` | Crear `Common/FormField` (`useId` + `htmlFor`, error y ayuda con `aria-describedby`) y migrar formulario a formulario. Es el cambio de más valor. |
| 2 | **Menú de cuenta sin semántica de menú.** El disparador declara `aria-haspopup="menu"`, pero el panel no tiene `role="menu"`, no recibe el foco, **no se cierra con Esc** y solo se cierra con `mousedown` fuera. | `Layout/AccountDropdown.tsx` (cierre en l.34-48) | Reescribir con Headless UI `Popover` o `Menu`: foco, Esc y retorno de foco gratis. |
| 3 | **`ProfileOptionsModal` no usa `Modal`.** Overlay propio con `role="dialog"`: sin trampa de foco ni retorno de foco, el fondo sigue siendo tabulable y usa `z-[100]` (por eso es una de las supresiones de ESLint). | `ProfileOptionsModal.tsx:366` | Migrar a `<Modal dismiss="explicit" size="lg">`. Quita además supresiones de z-index y de textos. |
| 4 | **Asistente inicial sin semántica de diálogo.** Pantalla completa `fixed inset-0` sin `role="dialog"`, sin título accesible ni trampa de foco. | `Onboarding/SetupWizard.tsx:326` | `Modal dismiss="none" size="full"` o, como mínimo, `role="dialog" aria-modal aria-labelledby` + `inert` en la raíz. |
| 5 | **Sidebar solo se expande con el ratón.** Con teclado la barra sigue plegada: las etiquetas están en el DOM (el lector las lee) pero un usuario que ve la pantalla y navega con Tab no las ve; `title` solo aparece al pasar el ratón. | `Sidebar.tsx` (`onMouseEnter`, sin `onFocus`) | Expandir con `focus-within` o `onFocus`/`onBlur` de la `<nav>`. |

## Prioridad 2: se usa, pero con fricción

| # | Problema | Dónde | Arreglo |
|---|---|---|---|
| 6 | Overlay bloqueante de «descargando ZIP» sin `role`, sin `aria-live` ni foco, y con `z-50` (la capa de toasts) en vez de `z-modal`. Ya existe `LoadingModal`. | `PublishModpackForm.tsx:2046` | Sustituir por `LoadingModal`. |
| 7 | Interruptores (toggles): `peer-focus:outline-none` + `ring-4 ring-lumina-300/20`. Un anillo al 20 % de opacidad es casi invisible y anula el contorno global. | `SettingsPage` (5), `JavaRuntimeSettings` | `peer-focus-visible:outline outline-2 outline-focus outline-offset-2`. |
| 8 | Campos con `focus:outline-none` sin indicador visible equivalente: `ProfileEditor.tsx:121` (el borde ya era `lumina-500`, no cambia) y `SettingsPage.tsx:519` (solo cambia el fondo). | ver arriba | Quitar `outline-none` y dejar el contorno global. |
| 9 | Texto atenuado sobre `surface-raised` da **4.04:1** (< 4.5). El propio `tailwind.config.js` dice «nunca sobre raised/hover». Hay al menos 8 líneas que lo hacen (búsqueda en una sola línea; puede haber más). | `grep "text-fg-muted.*bg-surface-raised"` | Usar `text-fg-secondary` (6.97:1) en esos casos. Un test que recorra los `className` evitaría reincidir. |
| 10 | El progreso de instalación solo tiene `role="progressbar"` en `ModpackCard`. No he comprobado la barra de `LoadingModal` ni el progreso de la pantalla de detalles. | `ModpackCard.tsx:583` | Revisar; añadir `role="progressbar"` + `aria-valuenow` y un `aria-live="polite"` con el porcentaje cada ~10 %. |

## Prioridad 3: pulido

- Contraste de bordes: `border-line` sobre superficie es 1.41:1. Vale para divisores
  decorativos, pero no para el borde de un control; los formularios ya usan `line-strong`
  (3.07:1, cumple 3:1). Conviene una regla de lint que prohíba `border-line` en `input`.
- Los destellos del avatar (`animate-ping`) son decorativos y respetan reduced-motion; no hacen falta cambios.
- Sin pestañas con `role="tab"` en toda la app: si hay secciones tipo pestaña, comprobar que usan botones con `aria-selected` o Headless UI `Tab`.

## Cómo evitar que vuelva a ocurrir

1. `eslint-plugin-jsx-a11y` (reglas `label-has-associated-control`, `no-static-element-interactions`,
   `click-events-have-key-events`): las dos primeras detectarían el problema 1 y 3.
2. `vitest-axe` en los tests de componentes que ya existen (`Modal`, `ConfirmDialog`, formularios).
3. Una pasada manual de 15 min con el Narrador de Windows por: Sidebar → menú de cuenta → opciones de perfil.

## Orden de trabajo sugerido

`FormField` + migrar EditModpackForm (1) → `ProfileOptionsModal` a `Modal` (3, además baja
supresiones) → menú de cuenta (2) → resto de P1 → P2 → lint/axe.
