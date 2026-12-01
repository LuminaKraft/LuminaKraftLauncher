# Etapa 5 · Revisión de alcance (Zoom Out)

Documento: `docs/design/diseno-visual.md` (completo, 1212 líneas).
Revisores: `egm-zoom-out` y `egm-inventive-catalyst`, en paralelo y sin contexto de la conversación.
Contexto que recibieron: `revision-visual-fase1.md`, `tailwind.config.js`, `src/App.css`, `src/utils/knownErrors.ts`, `src/components/Common/ConfirmDialog.tsx` y `src/components/RateLimitDialog.tsx`.

## egm-zoom-out

### Veredicto

El contexto basta: el objetivo y el motivo se entienden bien. El documento ataca la causa del problema (no hay una fuente única de estilos ni componentes compartidos), no solo los síntomas, y reutiliza bien Headless UI y `knownErrors.ts`. El fallo principal es el tamaño. Para una primera versión es demasiado grande: 10 fases, 8 componentes nuevos, un script propio con 12 reglas, línea base y tests propios, y objetivos de "cero en todo `src/`" que obligan a migrar también los formularios de 2000 líneas que solo usan los creadores. Además hay dos atajos baratos que el documento no plantea.

### Hallazgos

**Z-1. [Major] §7.2 Fases 0–9, §1 Objetivos: el alcance es demasiado grande para una primera versión.**
El plan junta tres trabajos en uno:
- arreglar lo que el jugador ve roto (claves que se ven tal cual, contraste, teclado, diálogos);
- unificar el aspecto;
- limpiar código muerto: las 628 variantes `dark:`, la escala `dark`, las ~185 mayúsculas, los `id` de `PlayerHeadLoader`, las sombras y los radios.

El tercero no lo nota nadie y es el que más diffs genera.

**Z-2. [Major] §1 O1/O2, §8.5 punto 1, §7.2 fase 8e: los objetivos de "cero en todo `src/`" contradicen el orden "de más a menos vista".**
O1 exige 0 `gray-*`/`blue-*` en todo `src/`, y O2 exige 0 `z-[…]`. Eso hace obligatorio migrar `PublishModpackForm.tsx` y `EditModpackForm.tsx`, que el propio documento sitúa al final por ser de uso minoritario y con riesgo de diffs enormes (§7.3).

Propuesta: redefinir O1/O2 para la primera versión como "las pantallas del jugador (fases 3–7) a cero y el resto no empeora (trinquete)". El cero absoluto pasaría a una segunda versión.

**Z-3. [Major] §8.2 Script `check-design-tokens.js` con línea base: se reinventa algo que ya hay.**
- El proyecto ya pasa `eslint` (versión instalada 9.39.4).
- La regla nativa `no-restricted-syntax`, con selectores sobre `Literal` y `TemplateElement`, cubre `color-family`, `hex`, `arbitrary`, `z-index`, `radius`, `shadow`, `dark-variant`, `outline-none` y `i18n-fallback`.
- ESLint ≥ 9.24 trae de serie las supresiones masivas (`--suppress-all` → `eslint-suppressions.json`). Eso es exactamente la "línea base que solo baja".
- Para casos justificados, `// eslint-disable-next-line` sustituye al comentario `design-ok:`.

Sobran el script propio, el archivo de línea base, `--update`, `scripts/__tests__/` y el cambio de `vitest.config.ts`. Solo `i18n-missing` justifica un script pequeño propio.

Ojo: `eslint.config.js` ignora `scripts/**`, y el script `lint` usa `--ext`, que no hace nada con la configuración plana.

**Z-4. [Major] §2.1, §2.3, §9 Alternativas: falta la alternativa más barata para "dos grises y dos azules".**
El autor ya decidió que `gray` pase a ser `slate` y que `blue` pase a ser `lumina`. Esa decisión se puede aplicar en un solo commit de `tailwind.config.js`, redefiniendo `gray` con los valores de `slate` y `blue` con los de `lumina`. Así los 813 + 292 usos quedan coherentes al momento, sin tocar 87 archivos. La migración a nombres por función puede hacerse después, pantalla a pantalla, solo donde se toque.

Cubre directamente R3 y deja §2.3 como guía en lugar de requisito. §9 debería al menos mencionarla. No arregla el contraste del botón principal (`lumina-600` sigue en 4,10:1), así que A-01 sigue haciendo falta.

**Z-5. [Major] §3.7 `Card`, §3.8 `Badge`, §3.9 `EmptyState`, §3.11 `PageHeader`: componentes que podrían ser clases.**
El propio documento usa clases para `.page` y `.input-field` "en lugar de otro componente". `Card` no tiene lógica, y `.card` ya existe en `App.css:88`. `PageHeader` es un `h1` + `p` + hueco para botones. `EmptyState` se usa en 4 sitios. Cada componente añade un archivo, un test y una API que mantener.

Sí se justifican `Button`, `IconButton`, `Modal` y `ConfirmDialog`. `Badge` solo se justifica por "no pintar si está vacía", y eso es una condición de una línea en `VersionsSection`.

**Z-6. [Nit] §3.3, §3.5, §3.7, §3.9: props pensadas para el futuro.**
- `Button`: la variante `success` y el tamaño `lg`.
- `Card`: `as` y `padding="none"`.
- `Modal`: cinco tamaños, `description` y, a la vez, `dismissible` y `closeOnBackdrop`.
- `EmptyState`: `action` como objeto.

Mejor empezar con lo que piden las ventanas reales y añadir props cuando aparezca el segundo uso.

**Z-7. [Nit] §2.6 Capas: la escala con nombre duplica la que ya trae Tailwind.**
Tailwind ya trae `z-10/20/40/50`. Basta con prohibir `z-[…]` y documentar qué valor va en cada capa.

**Z-8. [Nit] §4.1 A-06: el margen de los toasts queda atado a `PageHeader`.**
"Margen superior igual al alto de `PageHeader` (64 px)" acopla los toasts a un componente que todavía no existe. Mejor un valor fijo en la configuración del `Toaster`, o la posición `bottom-right`.

**Z-9. [Nit] §4 y §5.2–5.3: demasiado detalle de bajo nivel.**
Las tablas con número de línea y con el texto exacto de cada traducción duplican la revisión de la fase 1 y quedan desfasadas en cuanto se toca el primer archivo.

**Z-10. [Nit] §8.2, O1: el script no mira `App.css`.**
Quedan fuera hex que siguen en `App.css` y que la fase 1.2 no nombra: `.unsaved-changes-pulse` (`#ef4444`) y `.animate-shimmer` (`rgba(101,163,13,…)`, un verde que no es de la marca).

**Z-11. [Nit] §8.4 Capturas: el protocolo es caro para una primera versión.**
Basta con capturas de las pantallas de R1–R3, antes y después, a un solo tamaño, y la segunda resolución solo donde cambie la distribución (A-30, A-71).

### Qué recortar en la primera versión

- **Secciones y reglas de aspecto:**
  - §2.4 Radios
  - §2.5 Sombras
  - §2.7 salvo el ancho de página
  - la eliminación de las 628 variantes `dark:` y de las clases "claras" (solo en las líneas que ya se toquen)
- **Fase 9 completa.**
- **Fase 8e** (publicar/editar), con A-110, A-111 y L-07.
- **Fase 8c** (asistente, A-100–A-102).
- **Componentes:** `Card`, `PageHeader`, `EmptyState` y `Badge` como componentes, `DiscordIcon` (A-10) y `brandColors.ts` (A-74, A-84, A-102).
- **Reglas del script:** `radius`, `shadow`, `arbitrary`, `muted-on-raised`, `raw-toast`, `outline-none`; los tests del script y el cambio de `vitest.config.ts`.
- **Textos:** §5.1 regla 6 (las ~185 mayúsculas) y §5.5 (renombrar nombres técnicos).
- **Arreglos menores:** A-08, A-22, A-23, A-31, A-56, A-57, A-91.
- **Accesibilidad:** la barra de progreso de §6.3, la auditoría de `htmlFor` de §6.3, §6.4 y la prueba con el Narrador (9.4).
- **L-xx:** todos fuera salvo L-03, que R2 necesita.

### Mínimo que todavía cumple R1–R3

1. **Colores:**
   - redefinir `gray` = `slate` y `blue` = `lumina` en `tailwind.config.js`;
   - solo los tokens de función imprescindibles: `primary`/`primary-hover`, `focus` y los de estado;
   - `.btn-primary` y `.sidebar-item.active` a `lumina-700`/`800`;
   - degradados morados a marca;
   - toasts a `bg-surface`, a la capa superior y sin tapar la cabecera.
2. **`.focus-ring`** corregido (sin la opacidad `/50`) y aplicado.
3. **Componentes:**
   - `Button` y `IconButton` con `label` obligatoria;
   - `Modal` sobre Headless UI, con la prueba de toasts hecha primero;
   - `ConfirmDialog` único.
   - Migrar las ventanas de los recorridos y las que tapan los toasts (importar, `KnownErrorModal`/`UnknownErrorModal`, galería, `UsernameRequiredDialog`, error de conexión). El resto, de forma gradual.
4. **`ModpackCard`** con el patrón de enlace que cubre toda la tarjeta (R1).
5. **i18n:**
   - las 30 claves que faltan;
   - los textos fijos de las pantallas de R1–R3;
   - quitar `t() || '…'` y los textos por defecto en el segundo argumento.
6. **L-03** para R2.
7. **Ancho de página común** (`.page`) y títulos iguales (A-40, A-70, A-71) para R3.
8. **Barandilla con ESLint** (`no-restricted-syntax` + supresiones masivas) más un comprobador pequeño de claves i18n.

## egm-inventive-catalyst

Veredicto: hay compromisos falsos: 8 Major y 6 Nit. Los más importantes son
C-5 (el arreglo del ZIP dañado no funcionaría como dice el documento) y
C-1/C-2 (las reglas de contraste y foco no se cumplen tal como están escritas).

**C-1. [Major] §2.2 regla del texto apagado, §6.1, §8.2 `muted-on-raised`: el script casi nunca puede detectarla.**
El script solo la ve si texto y fondo están en el mismo `className`, pero el
fondo suele estar en un elemento padre. Además, `.input-field` pasa a
`bg-surface-raised` en `App.css`, con un placeholder slate-400: es justo la
combinación prohibida, en un archivo que el script no lee.
- *Propuesta:* que `fg-muted` sea una variable CSS que la propia superficie
  elevada cambia a slate-300. La regla desaparece.
- *Coste:* sobre superficie elevada "apagado" y "secundario" se ven igual;
  Tailwind 3 necesita el formato `<alpha-value>`.

**C-2. [Major] §2.2 anillo de foco, §3.2: el hueco no toma "el color del fondo de detrás".**
`ring-offset-app` es un color sólido, así que sale un halo slate-900 dentro de
tarjetas y modales. Los contrastes por superficie de la tabla no son los que se
pintan.
- *Propuesta:* usar `outline` con `outline-offset-2` (el hueco es
  transparente), que además se ve en el modo de alto contraste de Windows.
- *Coste:* en WebKitGTK antiguo el `outline` puede salir cuadrado.

**C-3. [Major] §2.6, §3.1, A-06: toasts encima de un `Modal`.**
Headless UI deja inerte lo que queda fuera del diálogo. Un toast se pintaría,
pero no se podría pulsar ni se anunciaría. Ningún `z-index` lo arregla, y el
plan B no está garantizado.
- *Propuesta:* un error que nace dentro de un `Modal` se muestra dentro de él
  con `ErrorMessage`, no con un toast. La prueba 2.1 deja de bloquear.
- *Coste:* cada modal que puede fallar necesita su hueco de error. Los toasts
  que llegan de fondo con un modal abierto siguen inertes.

**C-4. [Major] §7.1, fase 1.2, §9.3: durante las fases 1–8 conviven más colores que ahora.**
Es justo el motivo que §9.3 usa para descartar el botón de texto oscuro.
`.btn-primary` pasa a lumina-700 en la fase 1, mientras que los
`bg-lumina-600`/`bg-blue-600` del JSX esperan a su fase: tres azules durante
semanas.
- *Propuesta:* en la fase 1, `colors.gray = slate` y `colors.blue = lumina`. Las
  fases 3–8 pasan a ser solo cambios de nombre sin cambio visual.
- *Coste:* las clases "mienten" durante la migración; el cambio de tono llega a
  toda la app a la vez; los morados de marcas de terceros no entran.

**C-5. [Major] §5.4, L-03, R2: el arreglo del ZIP dañado no llega con la versión y da un mensaje equivocado.**
1. `knownErrors.ts` da prioridad a la lista remota por `id`. Como `eocd` ya
   existe en la remota, los patrones nuevos de la copia local se ignoran
   mientras haya red. *(Comprobado en `src/utils/knownErrors.ts:220–222`.)*
2. `eocd` dice "El archivo descargado está corrupto. Haz clic en Reintentar"
   y reintenta solo. Para un ZIP que el jugador ha elegido, eso no sirve.
- *Propuesta:* una entrada nueva (`import_zip_corrupt`) sin reintento y con su
  propio texto, o usar `matchKnownError` solo para clasificar y sacar el texto
  de `locales`.
- *Coste:* patrones que se solapan; el orden decide cuál gana.

**C-6. [Major] §3.3 `type="button"` por defecto, L-07, §7.1.**
Migrar el botón de un formulario con ese valor por defecto cambia lo que hace,
y eso no puede ir en un `refactor(ui):`.
- *Propuesta:* `type` obligatorio en TypeScript, como `label` en `IconButton`,
  o `submit` por defecto, como en HTML.
- *Coste:* escribir `type` en unos 201 botones, o mantener el riesgo de
  envíos accidentales.

**C-7. [Major] O1, §2.3, §8.2 `color-family`: se prohíbe una lista y pasa todo lo demás.**
`red-*`, `green-*`, `amber-*`, `white`, `sky-`, `emerald-`, `orange-`… no
están prohibidos. El hover de `success` usa green-800, que no es un token.
- *Propuesta:* lista de permitidos: tokens + `lumina-*` + `black/NN`; el resto
  con excepción explícita.
- *Coste:* más excepciones al principio.

**C-8. [Major] O3, O4, O5, salida de la fase 9: los objetivos dependen de permisos L-xx que pueden no darse.**
- *Propuesta:* separar cada objetivo en parte visual (siempre exigible) y parte
  que depende de un L concreto ("O-x cumplido salvo L-yy no aprobado").

**C-9. [Nit] A-06: margen de 64 px de los toasts.** Ata la posición al alto de
`PageHeader`, que no es fijo y aún no existe en la fase 1.4. *Propuesta:*
`bottom-right`.

**C-10. [Nit] §3.6: `ConfirmDialog` por defecto en `warning`, sin botón de aviso.**
`Button` no tiene variante `warning`. *Propuesta:* dos variantes (`danger` y
normal) y que el icono dé el tono.

**C-11. [Nit] §3.5 `dismissible` + `closeOnBackdrop`.** Dos booleanos con una
combinación sin sentido. *Propuesta:* `dismiss: 'any' | 'explicit' | 'none'`.

**C-12. [Nit] Las 628 `dark:` se borran pantalla a pantalla.** *Propuesta:* un
codemod en la fase 1 las quita de una vez y deja limpios los diffs siguientes.

**C-13. [Nit] §8.2 línea base frente a "lint con 0 avisos".** El aviso de
"actualiza la línea base" contaría como aviso. *Propuesta:* que el script la
baje solo.

**C-14. [Nit] Opacidades del borde de marca.** `/40` en `Card`, `/30` en los
tintados y `lumina-600/30` en `.card`. Fijar un solo valor en 2.2.

## Coincidencias entre los dos revisores

- **Redefinir `gray` = slate y `blue` = lumina en `tailwind.config.js`** (Z-4,
  C-4). Lo proponen los dos, por motivos distintos: menos trabajo, y que no
  haya tres azules durante la migración.
- **Toasts sin margen de 64 px** (Z-8, C-9).
- **API del `Modal` más pequeña** (Z-6, C-11).
- **El script tal como está no cubre lo que promete** (Z-3, Z-10, C-1, C-7,
  C-13). Uno propone pasarlo a ESLint; el otro, cambiarlo a lista de
  permitidos.
