# Informe de resolución (ronda 1)

**Status: resolved** — el autor aprobó todas las propuestas (2026-12-01). Decisiones: D-1 (b), D-2 (a), D-3 (a), D-4 (a), D-5 `outline`, D-24 `type` obligatorio. Aplicado en `docs/design/diseno-visual.md` (versión 1).

**Documento:** `docs/design/diseno-visual.md` (especificación, líneas 1–897; algunas decisiones tocan también §7–§9).
**Entradas:**
- [zoom_out_report.md](./zoom_out_report.md) (etapa 5)
- [comprehension_report.md](./comprehension_report.md) (etapa 6)
- [critic_report.md](./critic_report.md) (etapa 7)

**Qué significa cada propuesta:**
- **ARREGLAR:** la crítica es válida y propongo el cambio.
- **DECIDIR:** la crítica es válida y hay más de una respuesta razonable; la decides tú.
- **RECHAZAR:** el revisor se equivoca, con pruebas.
- **DESCARTAR:** es menor y no merece el cambio.

No hay ninguna crítica que rechazar: las afirmaciones comprobables se han comprobado y son ciertas, salvo la mía sobre L-01 (D-n01).

---

## A. Decisiones de alcance (etapa 5)

Van primero porque cambian el tamaño de todo lo demás.

### D-1 · Unificar colores en la configuración (Z-4, C-4, R7-13) — DECIDIR
- **Qué dicen:** redefinir en `tailwind.config.js` `gray` con los valores de `slate` y `blue` con los de `lumina`. Con un solo commit las ~1100 clases toman el color definitivo, sin tocar 87 archivos. Durante la migración no conviven tres azules, y las fases 3–8 pasan a ser cambios de nombre sin cambio visual.
- **En contra:** las clases "mienten" (pone `gray` y pinta slate) y el cambio de tono llega a toda la app a la vez (es pequeño: `gray-800` `#1f2937` frente a `slate-800` `#1e293b`). Los morados no entran.
- **Opciones:**
  - (a) Se hace en la fase 1, y los nombres por función se mantienen como objetivo pantalla a pantalla.
  - (b) Se hace en la fase 1, y los nombres por función solo se aplican donde se toque. O1 se queda en "sin colores fuera de la paleta unificada".
  - (c) No se hace, como ahora.

### D-2 · Tamaño de la primera versión (Z-1, Z-2, Z-5, Z-11) — DECIDIR
- **Qué dicen:** el plan mezcla tres trabajos: lo que el jugador ve roto, unificar el aspecto y limpiar código muerto. El tercero no lo nota nadie. Proponen dejar fuera de la primera versión:
  - la fase 9 (limpieza);
  - la fase 8e (formularios de creadores);
  - la fase 8c (asistente);
  - las escalas de radios y sombras;
  - las 628 `dark:` salvo en las líneas que ya se toquen;
  - las ~185 mayúsculas y §5.5;
  - `Card`, `PageHeader`, `EmptyState`, `Badge`, `DiscordIcon` y `brandColors.ts`;
  - los 🟢 menores;
  - parte de la accesibilidad (barra de progreso, `htmlFor`, tamaño de pulsación, Narrador);
  - todos los L-xx salvo L-03.

  Los objetivos O1/O2 pasarían a "pantallas del jugador a cero y el resto no empeora".
- **Opciones:**
  - (a) Aceptar el recorte completo: el documento se reescribe como "Versión 1" y lo demás pasa a "Versión 2".
  - (b) Recorte parcial: se eligen qué bloques salen.
  - (c) Mantener el alcance actual.

### D-3 · Herramienta de comprobación (Z-3, C-7, C-13, R7-08, K-1, K-14) — DECIDIR
- **Qué dicen:** el script propio reinventa algo que ya hay. ESLint 9.39 (comprobado en `node_modules`) tiene `no-restricted-syntax` y "supresiones masivas" (`--suppress-all`), que es exactamente la "línea base que solo baja". Además, el script tal como está no mide lo que prometen O1/O4:
  - no detecta texto fijo en JSX;
  - prohíbe una lista de colores y deja pasar el resto;
  - no mira `App.css`.
- **Opciones:**
  - (a) ESLint con `no-restricted-syntax` + supresiones masivas, con una **lista de permitidos** de colores y una regla para texto fijo en JSX (`JSXText` con letras). Más un script pequeño solo para las claves i18n que faltan. `App.css` se revisa a mano en la fase 1.2.
  - (b) Script propio como ahora, pero con lista de permitidos, `App.css` incluido y una regla de JSX.
  - (c) Rebajar O1/O4 a lo que el script actual mide.

### D-4 · Componentes que podrían ser clases (Z-5, Z-6, C-11) — DECIDIR
- **Qué dicen:** `Card`, `PageHeader`, `EmptyState` y `Badge` no tienen lógica; basta con clases en `App.css` (como `.page`). Y varias props están pensadas para el futuro: `success`, `lg`, `as`, `padding="none"`, cinco tamaños de `Modal`, `dismissible` + `closeOnBackdrop`.
- **Opciones:**
  - (a) Solo `Button`, `IconButton`, `Modal`, `ConfirmDialog` y `ErrorMessage` como componentes; lo demás, clases. Props mínimas.
  - (b) Mantener los 8 componentes, pero con props mínimas.
  - (c) Mantenerlo como está.

---

## B. Importantes (🟡)

### D-5 · Anillo de foco (R7-01, C-2, K-3) — ARREGLAR, con elección
- **Problema:** `ring-offset-app` pinta una franja oscura fija; los contrastes de la tabla no son los reales.
- **Propuesta:** usar `outline` en lugar de `ring`: `focus-visible:outline focus-visible:outline-2 focus-visible:outline-offset-2 focus-visible:outline-focus`. El hueco es transparente, así que el contraste se mide contra el fondo real. También se ve en el modo de alto contraste de Windows.
  - Coste: en WebKitGTK antiguo el contorno puede salir cuadrado.
  - Se reescriben §2.2 (fila `ring-focus` y párrafo), §3.2 y la regla de §6.2 ("prohibido quitar el outline de foco sin sustituto").

### D-6 · Cierre de las ventanas (R7-02, R7-03, C-11) — ARREGLAR
- **Problema:** 8 ventanas que hoy no se cierran con Esc ni pulsando fuera lo harían con `Modal`. Además, Headless UI no distingue Esc del clic fuera.
- **Propuesta:**
  - `Modal` recibe `dismiss: 'any' | 'explicit' | 'none'`, **obligatorio y sin valor por defecto**:
    - `any`: Esc, X y clic fuera;
    - `explicit`: Esc y X, sin clic fuera;
    - `none`: nada.
  - Cada ventana conserva su comportamiento actual, en la tabla de D-12.
  - Añadir Esc donde hoy no existe es **L-10** y va con permiso.
  - Cómo se hace `explicit` con Headless UI: a `Dialog` se le pasa un `onClose` vacío, y Esc se gestiona con `onKeyDown` en el panel. Test en §8.3.

### D-7 · Toasts y errores con una ventana abierta (R7-04, C-3) — ARREGLAR
- **Propuesta:**
  - Regla: un error que nace dentro de una ventana se muestra **dentro de ella** con `ErrorMessage`, no con un toast.
  - Los toasts que llegan de fondo con una ventana abierta se aceptan como limitación conocida: se ven, pero el lector de pantalla no los anuncia.
  - La prueba 2.1 deja de bloquear y comprueba que pulsar un toast no cierra la ventana.
  - El plan B del `Portal` se quita.
  - `Toaster` con `containerStyle={{ zIndex }}`.

### D-8 · Dos ventanas a la vez (R7-05) — ARREGLAR
- **Propuesta:**
  - Documentar el caso asistente + login de Microsoft (`LoadingModal`) en el nuevo apartado de riesgos (D-15).
  - Probarlo en la fase 2.1.
  - Regla: si una ventana abre otra, la segunda se monta **dentro** de la primera (Headless UI admite diálogos anidados).
  - Si para eso hay que mover dónde se monta `LoadingModal`, es **L-11**.

### D-9 · `z-index` en estilos en línea (R7-06) — ARREGLAR
- **Propuesta:** añadir a la tabla 2.3:
  - `AccountDropdown.tsx:93` (`zIndex: 1000`) → `z-dropdown`;
  - `ModpackScreenshotGallery.tsx:251` (`9999`) → `z-modal`.

  La regla de capas también cuenta `zIndex` en `style`.

### D-10 · Contrato del `ConfirmDialog` único (R7-07, C-10) — ARREGLAR
- **Propuesta:**
  - Nunca se cierra solo: quien lo usa lo cierra en `onConfirm`/`onCancel`.
  - Esc y "Cancelar" llaman a `onCancel`.
  - `variant: 'danger' | 'default'` es obligatorio; se quita `warning`, que no tiene color.
  - Tabla de los 8 sitios que lo usan, con la variante y quién cierra hoy.

### D-11 · Objetivos que dependen de un L-xx (R7-09, C-8) — ARREGLAR
- **Propuesta:** cada objetivo se separa en una parte visual (siempre exigible) y "si se aprueba L-yy". R2 queda condicionado a L-03. La salida de la fase 9 dice "cumplido salvo los L no aprobados".

### D-12 · Inventario de ventanas (R7-15, K-2, R7-n04/design N4) — ARREGLAR
- **Propuesta:** copiar a §4.12 la tabla de ventanas con un código cada una, una cifra única y su comportamiento de cierre actual (para D-6). Corregir:
  - la cuenta (la de `App.tsx` es la ventana de reinicio `:381`, no la pantalla de error, que no es una ventana);
  - "ninguna se anuncia como diálogo" (`RateLimitDialog` sí);
  - "las 17 restantes".

### D-13 · ZIP corrupto al importar (R7-10, C-5) — ARREGLAR
- **Propuesta:**
  - Entrada nueva `import_zip_corrupt` en la copia local, sin reintento y con su propio texto: "El ZIP elegido está dañado o incompleto. Vuelve a descargarlo o elige otro archivo".
  - Como esa entrada no existe en la lista remota, llega con la versión.
  - Corregir en §5.4 la explicación de cómo se mezclan las dos listas (la remota gana por `id`).

### D-14 · Contrastes sin calcular (R7-11) — ARREGLAR
- **Calculados ahora:**
  - texto de estado sobre su fondo tintado al 10 %: 5,9–7,7:1;
  - `text-fg-secondary` sobre tintado de marca: 8,5:1.
- **Cambios:**
  - los degradados con texto encima empiezan en `lumina-700` (blanco 5,9:1), no en `lumina-600` (4,1:1);
  - las insignias sobre imágenes llevan fondo `bg-app/80` (blanco ≥ 9,6:1 en el peor caso, con la imagen en blanco puro).

### D-15 · Riesgos en un solo sitio (R7-14) — ARREGLAR
- **Propuesta:** nueva subsección §1 "Riesgos y mitigaciones". Junta:
  - Headless UI y toasts;
  - ventanas anidadas;
  - cierre de ventanas;
  - `type` de botones;
  - lista remota de errores;
  - L-01;
  - diffs grandes.

### D-16 · Toasts abajo a la derecha (R7-12, Z-8, C-9, K-10) — ARREGLAR
- **Propuesta:** `position="bottom-right"` y se quita el número de 64 px.

### D-17 · Justificar decisiones y alternativas que faltan (R7-13, R7-16) — ARREGLAR
- **Propuesta:**
  - Citar §9.x con número y poner el motivo técnico primero; "lo eligió el autor" queda como dato, no como razón.
  - Añadir a §9:
    - sustituir `theme.colors` en lugar de `extend`;
    - redefinir `gray`/`blue` (según D-1);
    - quedarse con las escalas numeradas en lugar de nombres por función;
    - el patrón de tarjeta.

### D-18 · Glosario (R7-17) — ARREGLAR
- **Propuesta:** glosario corto al final de §1: toast, ventana emergente / `Modal`, atrapar el foco, nombre accesible, lector de pantalla, inerte, hover, spinner, esqueleto de carga, props, token, commit.

### D-19 · Un nombre por concepto (R7-18) — ARREGLAR
- **Propuesta:** "ventana emergente" en el texto y `Modal` para el componente. "Mostrar" en lugar de "pintar".

### D-20 · "El prompt" (R7-19, K-9) — ARREGLAR
- **Propuesta:** enlazar `../prompt-diseno-visual.md` la primera vez como "encargo original".

### D-21 · Movimiento reducido (R7-20) — ARREGLAR
- **Propuesta:** reescribir §6.5:
  - `App.css:40` cubre CSS cuando el sistema pide reducir movimiento;
  - el modo de bajo consumo solo quita el desenfoque en CSS;
  - `AnimationContext.tsx:32` mira "Habilitar animaciones" y el modo de bajo consumo, pero no la preferencia del sistema (L-08).

### D-22 · Pregunta del asistente (R7-21) — ARREGLAR
- **Propuesta:** P3 en "Preguntas abiertas": "¿el asistente pasa al botón azul de marca o mantiene el blanco?". A-100 remite a P3.

### D-23 · Inglés, fases y listas (R7-22, K-6, K-13) — ARREGLAR
- **Propuesta:**
  - Regla 6: solo afecta a las mayúsculas en `es`.
  - §5.5 con los textos nuevos en inglés.
  - "Revisión de la fase 1" pasa a llamarse "revisión previa" en todo el documento.
  - "Fase 0 (§7.2)" siempre igual.
  - Una sola lista de pantallas sin ver.

### D-24 · Botones de formulario (K-5, C-6) — ARREGLAR, con elección
- **Propuesta:** `type` **obligatorio** en `Button`, igual que `label` en `IconButton`. El compilador obliga a escribirlo en cada migración, así que conservar el valor actual deja de ser un cambio de lógica y L-07 desaparece.
  - Coste: escribir `type` en ~201 botones.
  - Alternativa: `submit` por defecto, como en HTML.

### D-25 · ¿Quién es "tú"? (K-7, R7-n11) — ARREGLAR
- **Propuesta:**
  - En la cabecera: "Autor y quien aprueba: Nek4z. Implementa: agente (Claude) o persona del equipo".
  - Todo "tu permiso" pasa a "permiso del autor".

---

## C. Menores (🟢)

| Id | Propuesta | Cambio |
|---|---|---|
| D-n01 | ARREGLAR | **L-01, corregir mi afirmación.** Solo se inserta la primera letra; no hay riesgo de inyección. El motivo real es que `innerHTML` sobre un nodo de React desincroniza el DOM. *(Comprobado en `ModpackDetailsRefactored.tsx:313`.)* |
| D-n02 | ARREGLAR | A-70 usa `navigation.account`, que existe; se quita `account.title`. |
| D-n03 | ARREGLAR | Excepciones documentadas en §2.2: `black/60` (fondo de ventanas), `black/70` (oscurecido de imágenes), `scale-[0.98]`, `max-h-[85vh]`. Hover de `success` → token `success-solid-hover` (`#166534`) o quitar `success` según D-4. |
| D-n04 | ARREGLAR | Regla de títulos en §6.3: un `h1` por pantalla (el de la página). El nombre de usuario de la barra lateral deja de ser `h1`. |
| D-n05 | ARREGLAR | Tarjeta: los botones de dentro van después del título en el DOM y con `relative z-10`; la tarjeta entera muestra el foco con `focus-within`. |
| D-n06 | ARREGLAR | Fase 1.2 nombra los hex de `App.css` (`.unsaved-changes-pulse` → `danger-solid`; `.animate-shimmer` → `lumina`). |
| D-n07 | DESCARTAR | Numerar las H3 de §1: no aporta. |
| D-n08 | ARREGLAR | Tablas de props con 4 columnas siempre; sin celdas vacías. |
| D-n09 | ARREGLAR | Tabla 5.3 con nombres de archivo completos y la celda "Texto" rellena. |
| D-n10 | ARREGLAR | Leyenda de abreviaturas en la tabla 2.2. |
| D-n12 | DESCARTAR | Prioridad con texto además del emoji: el documento ya dice qué significa cada emoji en §4. |
| D-n13 | ARREGLAR | La regla de mayúsculas cubre también los títulos de `knownErrors.ts`/`known-errors.json` en castellano. |
| D-n14 | ARREGLAR | Quitar las expresiones coloquiales ("a trozos", "a pelo", "es gratis", "Choca"). |
| D-n15 | ARREGLAR | Misma precisión en los contrastes; frase del foco con su excepción; quitar "única regla de combinación". |
| D-n16 | ARREGLAR | `.btn-warning`: "no tiene variante propia: sus usos pasan a `secondary`". |
| D-n17 | ARREGLAR | Regla de espacios de nombres: "no se crean espacios de primer nivel nuevos". |
| D-n18 | ARREGLAR | La regla de `type` en un solo sitio; "ver L-06"; umbral "3 o más pantallas". |
| D-n19 | ARREGLAR | A-32 como diagnóstico con criterio de salida: "al cambiar de pantalla no se ve el fondo vacío". |
| D-n20 | ARREGLAR | Cifras exactas con su fuente (las ~185 mayúsculas se cuentan con el script de la fase 0). La comprobación de `htmlFor` pasa al plan. |
| D-n21 | ARREGLAR | Estado de la cabecera "Propuesto (pendiente de revisión)"; R1: "en cada paso con Tab el elemento activo muestra el anillo de foco". |

**Recuento:**

| Tipo | Cantidad |
|---|---|
| Por decidir | 4 (D-1 a D-4) |
| Arreglos importantes | 21 (2 con elección: D-5 y D-24) |
| Arreglos menores | 18 |
| Descartados | 2 |
| Rechazados | 0 |
