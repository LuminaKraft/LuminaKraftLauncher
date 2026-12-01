# Etapa 7 · Revisión crítica (ronda 1)

Documento: `docs/design/diseno-visual.md`, especificación (líneas 1–897, §1–§6).

Revisores: `egm-design` y `egm-structural` (con la norma `feature-spec-standard`) y `egm-style`. Los tres terminaron; no hay revisores "sin ejecutar".

Contexto: `revision-visual-fase1.md`, `tailwind.config.js`, `src/App.css`, `src/utils/knownErrors.ts`, `src/components/Common/ConfirmDialog.tsx`, `src/components/RateLimitDialog.tsx`.

**Veredicto:** ningún bloqueante. Hay que revisar el documento: tras quitar duplicados quedan 22 hallazgos importantes (🟡) y unos 25 menores (🟢).

Comprobado en el código por el orquestador: `AccountDropdown.tsx:93` (`zIndex: 1000`), `ModpackScreenshotGallery.tsx:251` (`zIndex: 9999`), `ModpackDetailsRefactored.tsx:313` (solo inserta `displayName.charAt(0)`), `App.tsx:381` (ventana de reinicio sin listar), `Sidebar.tsx:134/155` (`h1`) y `knownErrors.ts:220–222` (la lista remota gana a la local).

Los códigos entre paréntesis remiten a hallazgos parecidos de las etapas 5 y 6 (`Z-`, `C-`, `K-`).

## 🟡 Importantes

| Id | Revisores | Dónde | Problema | Propuesta del revisor |
|---|---|---|---|---|
| R7-01 | design M1, style M6 (+C-2, K-3) | §2.2 l. 172/177–180 frente a §3.2 l. 340–341 | El hueco del anillo de foco dice "color de detrás", pero `.focus-ring` fija `ring-offset-app`: una franja oscura dentro de tarjetas y ventanas. Los contrastes de la tabla no describen lo que se construye. | Elegir: `ring-offset-app` en todas partes y corregir el texto, `ring-offset` por superficie, o `outline` con `outline-offset` transparente (C-2). |
| R7-02 | design M2 | §3.5 l. 396, 400–401; A-05, A-121, O3 | Por defecto `Modal` se cierra con Esc y pulsando fuera. Hoy 8 ventanas no lo permiten (`ProfileOptionsModal`, `PublishModpackForm`, importar, `UpdateDialog`, `FailedModsDialog`, `ModpackValidationDialog`, `UsernameRequiredDialog`, `LoadingModal`). Migrarlas tal cual es un cambio de funcionamiento sin código L-xx y puede perder datos a medio escribir. | Tabla de las ventanas con su forma de cierre decidida una a una; las que hoy no se cierran, como L-xx. |
| R7-03 | design M3 | §3.5 l. 401 | Headless UI v2 llama al mismo `onClose` con Esc y con el clic fuera, así que "se cierra con Esc pero no pulsando fuera" no sale directamente. | Documentar cómo se consigue y añadir un test en §8.3. |
| R7-04 | design M4 (+C-3) | §3.1 l. 328–334, §2.6 l. 272–273 | Toasts con una ventana abierta: pulsar el toast cuenta como "pulsar fuera" y cierra la ventana. El plan B (un `Portal` propio) seguiría inerte. Para bajar el z-index de `react-hot-toast` (9999 por defecto) hace falta `containerStyle`. | Ampliar la prueba de la fase 2.1 y revisar el plan B, o mostrar los errores de una ventana dentro de ella (C-3). |
| R7-05 | design M5 | §2.6 l. 274–275 | Dos ventanas abiertas a la vez (asistente + `LoadingModal` del login de Microsoft) son `Dialog` hermanos en `App.tsx`: cada uno puede volver inerte al otro y el foco queda impredecible. | Anidarlas o permitir una sola a la vez, y probar asistente + login. |
| R7-06 | design M6 | §2.6, O2 l. 61 | Hay `z-index` en estilos en línea que ni la escala ni el script ven: `AccountDropdown.tsx:93` (1000) y `ModpackScreenshotGallery.tsx:251` (9999). El menú de cuenta quedaría por encima de las ventanas y de los toasts. | Añadirlos a la tabla de equivalencias y a la regla `z-index`. |
| R7-07 | design M7, N2 de C-10 | §3.6 l. 413–430 | El `ConfirmDialog` único cambia el contrato de los dos actuales: quién cierra después de confirmar, Esc llama a `onClose` en lugar de `onCancel`, y el valor por defecto pasa de `danger` a `warning`. Además, `warning` no tiene color de botón. | Reglas de cierre, tabla de props por sitio de uso y color de `warning` (o solo `danger`/normal). |
| R7-08 | design M8, style M4/M5 (+K-1, C-7, Z-10, C-1) | O1 l. 55–59, O4 l. 66–69, §2.2 regla del texto apagado, §6.6 | Los objetivos prometen más de lo que se puede comprobar. Ninguna regla detecta texto fijo en JSX. La lista de colores prohibidos deja fuera `red`, `green`, `amber`, `yellow`, `dark`, `black` y los hex de `App.css`. `muted-on-raised` no ve el fondo cuando está en el elemento padre. | Rebajar los objetivos a lo que se mide, o lista de permitidos + reglas nuevas + revisión manual explícita. |
| R7-09 | design M9 (+C-8) | R2 l. 119–124, O4 l. 68–69, §5.4 | R2 y parte de O4 dependen de L-03, que necesita permiso aparte; si no se aprueba, no se pueden cumplir. | Hacerlos condicionales a L-03, o separar parte visual y parte que depende de cada L. |
| R7-10 | design M10 (+C-5) | §5.4 l. 775–784 | `eocd` dice "descarga corrupta, reintenta", que es falso para un ZIP del jugador. Y la copia local no llega con la versión, porque la remota gana por `id`. | Entrada nueva (`import_zip_corrupt`) con texto propio y explicación corregida de cómo se mezclan las dos listas. |
| R7-11 | design M11 | §2.2 degradados l. 192–194, A-31, §6.1 | Contrastes sin calcular: texto blanco sobre `from-lumina-600` (4,10:1), insignias sobre imágenes, texto sobre fondos tintados. | Calcularlos y poner fondo opaco u oscurecido bajo las insignias sobre imagen. |
| R7-12 | design M12, style N8 (+Z-8, C-9, K-10) | A-06 l. 541, R3 | El margen de 64 px de los toasts no sale de ningún cálculo: `PageHeader` mide más, Explorar más todavía, y `OfflineBanner` empuja el contenido. | Calcular el alto real o dejar los toasts abajo a la derecha. |
| R7-13 | design M13 (+Z-4, C-4) | §2.8 l. 308–310, §9 | Faltan dos alternativas. Primera: sustituir `theme.colors` en lugar de usar `extend`, para que `gray`/`blue` dejen de existir al compilar. Segunda (etapa 5): redefinir `gray` = slate y `blue` = lumina. | Evaluarlas en §9. |
| R7-14 | structural M1 | §3.1, §3.3, §4.13, §5.4 | Los riesgos están repartidos y no hay un apartado de riesgos en la especificación. §7.3 no recoge L-01 ni el desfase de la lista remota. | Subsección "Riesgos y mitigaciones". |
| R7-15 | structural M2, style M11 (+K-2), design N4 | l. 37–40, O3 l. 64, A-05, A-121 | El inventario de ventanas no está en el documento y las cifras no cuadran. La tabla de la revisión tiene 17 filas (el 18 sale de contar `fixed inset-0`, y `RateLimitDialog` tiene dos). "Ninguna se anuncia como diálogo" es falso para `RateLimitDialog`. La ventana de reinicio (`App.tsx:381`) no está. | Copiar el inventario a §4.12 con un código por ventana y una cifra única. |
| R7-16 | structural M3, design N7 | §2.1 l. 145–148, §3.1 l. 324–325, §9 | Las decisiones se justifican con "decidido por el autor" y "la sección de alternativas" sin número. Faltan alternativas para los nombres por función y para el patrón de tarjeta. | Citar §9.x, dar primero el motivo técnico y añadir las dos alternativas. |
| R7-17 | style M1 | todo §1–§6 | Jerga sin definir para un lector no especialista: toast, nombre accesible, atrapar el foco, inerte, portal, hover, spinner, props, commits… | Glosario corto al final de §1. |
| R7-18 | style M2 | todo | Varios nombres para lo mismo: "ventana emergente", "diálogo", "ventana", `Modal`; "pintar" por "mostrar". | Un término fijo por concepto. |
| R7-19 | style M3, structural N2 (+K-9) | l. 146, 317, 325, 491, 673 | "El prompt" no se define ni se enlaza. | Enlazar `../prompt-diseno-visual.md` y numerar las referencias a §9. |
| R7-20 | style M7 | §6.5 l. 873–878 frente a l. 657 | Lo que se dice de "reducir movimiento" no cuadra con el código: el modo de bajo consumo solo quita el desenfoque, y `AnimationContext` sí mira el modo de bajo consumo. | Reescribir el párrafo. |
| R7-21 | style M8 | A-100 l. 628 | Una pregunta abierta escondida en una tabla: ¿el asistente pasa al botón azul de marca? | Moverla a "Preguntas abiertas" como P3. |
| R7-22 | style M9, M10 (+K-6, K-13) | §5.1 regla 6 frente a §5.5; l. 104–105 frente a 664 | El alcance de los textos en inglés no está claro. Las fases y las listas de pantallas sin ver se nombran de formas distintas. | Aclarar la regla 6, dar los textos nuevos en inglés y unificar los nombres. |

Pendientes de la etapa 6 que esta etapa no repite: **K-5** (botones de formulario: ¿refactor o L-07?; ver también C-6) y **K-7** (¿quién es "tú"?).

## 🟢 Menores

| Id | Revisor | Resumen |
|---|---|---|
| R7-n01 | design N1 | **Seguridad de L-01 exagerada.** Solo se inserta `displayName.charAt(0)`, que no puede inyectar nada útil. El riesgo real es que `innerHTML` sobre un nodo de React desincroniza el DOM (errores de `removeChild`). *Comprobado.* |
| R7-n02 | design N2 | Dos claves para el título de Cuenta: `account.title` (A-70, ese espacio no existe) y `navigation.account` (§5.3). |
| R7-n03 | design N3, K-8 | Los propios componentes saltan las reglas: hover `green-800`, `scale-[0.98]`, `max-h-[85vh]`, `bg-black/60`, `from-black/70`. |
| R7-n04 | design N5 | Dos `h1` por pantalla: `Sidebar.tsx:134/155` y `PageHeader`. Falta una regla de jerarquía de títulos en §6. |
| R7-n05 | design N6 | Patrón de tarjeta: no está claro el orden en el DOM o el `z` interno, ni si el foco se ve en el título o en toda la tarjeta (`focus-within`). |
| R7-n06 | design N8, Z-10 | Los hex de `App.css` (`.unsaved-changes-pulse`, `.animate-shimmer`) quedan fuera del script y de la fase 1.2. |
| R7-n07 | structural N1 | Las H3 de §1 no llevan número. |
| R7-n08 | structural N3, style N14 | Tablas de props con esquemas distintos y celdas "Tipo" vacías en §3.6. Falta la correspondencia de props del `ConfirmDialog` viejo al nuevo. |
| R7-n09 | structural N4 | Tabla 5.3: nombres abreviados (`Edit:1544`) y una celda "Texto" vacía. |
| R7-n10 | structural N5, style N6 | Abreviaturas sin definir en la tabla 2.2 ("app", "elevada", "hover"). |
| R7-n11 | structural N7, style N13 | Voz inconsistente: "tu permiso" frente a "permiso del autor" (= K-7). |
| R7-n12 | structural N8 | La prioridad se marca solo con emoji de color; conviene añadir texto (Alta/Media/Baja). |
| R7-n13 | structural N9 | La regla de mayúsculas no cubre los títulos de `known-errors.json`/`knownErrors.ts` ("Descarga Corrupta"). |
| R7-n14 | style N1, N2 | Expresiones coloquiales: "se nota hecha a trozos", "a pelo", "es gratis", "Choca". |
| R7-n15 | style N3, N4, N5 | Decimales distintos para el mismo contraste. "4,8:1 o más" tiene una excepción en la misma frase. "Única regla de combinación" es falso. |
| R7-n16 | style N7 | La frase sobre `.btn-warning` es confusa. |
| R7-n17 | style N9 | Una regla de espacios de nombres que se anula a sí misma, y subespacios nuevos (`common.imageAlt.*`). |
| R7-n18 | style N10, N15 | La regla de `type` aparece dos veces. Referencias poco precisas ("la lista de la sección 4", "si se repiten mucho"). |
| R7-n19 | style N11 (+K-12) | A-32 es una investigación, no un arreglo; necesita un criterio de salida. |
| R7-n20 | style N12 | Cifras sin fuente: "unos 185" y "80 campos / 74 label / 6 htmlFor". La tarea "hay que comprobar" debería ir al plan. |
| R7-n21 | style N16, N17 | El estado de la cabecera nombra un comando interno. "El foco se ve en todo momento" es vago. |

## Afirmaciones comprobadas que no hay que tocar (style)

- El patrón `zip.*corrupt` no reconoce "Corrupted zip" (`knownErrors.ts:169`).
- La lista remota se lee de `main` y la local rellena lo que falta (`knownErrors.ts:30`, `:220–222`).
- El modo de bajo consumo quita el desenfoque (`App.css:51–57`).
- Los textos por defecto de hoy son "Confirm"/"Cancel" (`Common/ConfirmDialog.tsx:24–25`).
- WCAG no exige contraste en botones desactivados.
