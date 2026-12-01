# Diseño visual coherente del launcher LuminaKraft

*   **Autor y quien aprueba:** Nek4z. "Con permiso del autor" significa que
    Nek4z lo aprueba de forma explícita antes de hacerlo.
*   **Implementa:** un agente (Claude) o una persona del equipo.
*   **Estado:** Aprobado (versión 1, tras la revisión 1)
*   **Fecha:** 2026-12-01
*   **Punto de partida:** [revisión previa](./revision-visual-fase1.md) (lo que
    se vio al recorrer la app) y el [encargo original](../prompt-diseno-visual.md).
*   **Revisión:** [informes de la revisión 1](./revision-1/goldfish_review_report.md).

--------------------------------------------------------------------------------

## 1. Objetivo y lo que NO entra

### 1.1 Resumen

Cada pantalla del launcher usa sus propios colores, botones y ventanas
emergentes. El jugador ve fallos: textos en inglés o como claves internas
(`modpacks.screenshots.noScreenshots`), botones con contraste insuficiente y
partes que no se pueden usar con teclado.

Este documento define una paleta única, cinco componentes comunes y los
arreglos de las pantallas que ve el jugador. No cambia qué hace el launcher:
solo cómo se ve, qué textos muestra y si se puede usar con teclado y con
lector de pantalla.

Se hace en dos versiones. La **versión 1** arregla lo que el jugador ve roto y
unifica el aspecto de sus pantallas. La **versión 2** (§10) limpia el código
muerto y las pantallas de creadores de modpacks.

### 1.2 El problema

Medido en la revisión previa (87 archivos `.ts/.tsx` de `src/`):

1.  **No hay una fuente única de colores.**
    *   Conviven dos grises: `gray-*` (814 usos) y `dark-*` (523). `dark` es una
        copia del `slate` de Tailwind.
    *   Conviven dos azules: `lumina-*` (230 usos, copia del `sky` de Tailwind) y
        `blue-*` (295).
    *   Hay 38 usos de morado fuera de la marca y 182 colores hex escritos a mano.
2.  **Cada pieza se reinventa.**
    *   201 botones, de los que solo 36 usan las clases comunes de `App.css`.
    *   17 ventanas emergentes (§4.12), cada una con su fondo, su capa (de `z-50`
        a `z-[10000]`) y su forma de cerrarse. Solo `RateLimitDialog` se anuncia
        como diálogo.
    *   Dos componentes `ConfirmDialog` distintos y dos `confirm()` del sistema.
3.  **El jugador ve fallos.**
    *   30 claves de traducción no existen y algunas se ven tal cual.
    *   Hay textos fijos en inglés ("Account", "Not linked", "Loading...") y en
        castellano fijo para jugadores en inglés ("Error de Conexión").
    *   Acerca de muestra una versión antigua, Versiones muestra insignias vacías
        y algunos errores técnicos salen en crudo.
4.  **No es accesible.**
    *   Texto blanco sobre el azul de los botones a 2,77:1 y 4,10:1 (el mínimo es
        4,5:1), y grises de texto a 1,94–3,07:1.
    *   Hay 3 atributos `aria-*` en toda la app.
    *   La tarjeta de modpack no se abre con teclado y el foco no lleva el estilo
        de la marca.

### 1.3 Objetivos de la versión 1

Cada objetivo tiene una parte visual, que siempre se exige, y, si depende de un
cambio de lógica (`L-xx`, §4.13), una parte que solo se exige si el autor lo
aprueba.

*   **O1. Una sola paleta.** Visual: `gray` y `blue` dejan de ser otros tonos,
    porque `tailwind.config.js` los redefine con los valores de `slate` y
    `lumina` (§2.1). Los morados de marca pasan a `lumina`. Los colores hex
    nuevos en `.tsx` los bloquea ESLint (§8.2).
*   **O2. Capas cerradas.** Visual: las ventanas emergentes, menús y toasts usan
    solo la escala de §2.5, también en `style={{ zIndex }}`. ESLint bloquea
    `z-[…]` nuevos.
*   **O3. Componentes comunes.** Visual: `Button`, `IconButton`, `Modal`,
    `ConfirmDialog` y `ErrorMessage` existen en `src/components/Common/` con
    tests. Las 14 ventanas de la versión 1 (§4.12) usan `Modal`. Hay un solo
    `ConfirmDialog`. Los dos `confirm()` del sistema solo se quitan si se
    aprueba L-06.
*   **O4. Textos completos.** Visual: el comprobador de claves (§8.2) da 0
    claves usadas que falten en `es` o en `en`. 0 textos fijos en las pantallas
    del jugador (lo vigila ESLint con supresiones; ver §8.2). Ningún
    `toast.error` recibe `error.message` sin procesar. Con L-03: un ZIP dañado
    da un mensaje para el jugador.
*   **O5. Accesibilidad AA en las pantallas del jugador.** Texto con contraste
    ≥ 4,5:1 (≥ 3:1 si es grande o es borde/icono que informa). Botones de solo
    icono con nombre accesible. Todo lo que se pulsa se usa con Tab y
    Enter/Espacio y muestra el contorno de foco de la marca. Las ventanas
    emergentes atrapan el foco y se lo devuelven al botón que las abrió. Con
    L-08: "reducir movimiento" del sistema también para las animaciones hechas
    con JS. Con L-09: `<html lang>` según el idioma.
*   **O6. Sin regresiones.** Cada fase deja la app funcionando: `npm run lint`
    sin errores ni avisos nuevos, `npm run test` en verde y capturas
    antes/después de las pantallas tocadas.

### 1.4 Lo que NO entra

*   **Rediseño.** No se cambia la distribución de las pantallas, la
    navegación, el tema oscuro ni la identidad de marca.
*   **Cambios de funcionamiento.** Los arreglos que los necesitan (`L-xx`,
    §4.13) van en commits aparte y solo con permiso del autor, uno a uno.
*   **Tema claro.** No existe y no se crea.
*   **Librerías nuevas.** Ninguna. `Modal` usa Headless UI, que ya está
    instalado.
*   **Backend, Rust y base de datos.** No se toca `src-tauri/` ni el
    repositorio del backend.
*   **Animaciones nuevas.** Solo se revisan las que hay.
*   **Lo que pasa a la versión 2** (§10): la limpieza de código muerto, las
    escalas de radios y sombras, los formularios de creadores, el asistente de
    primer inicio y los arreglos menores.

### 1.5 Riesgos y mitigaciones

| Riesgo | Mitigación |
|---|---|
| Headless UI deja inerte lo que está fuera de la ventana abierta: un toast lanzado mientras tanto se ve, pero el lector de pantalla no lo anuncia, y pulsarlo cuenta como "pulsar fuera". | Los errores de una ventana se muestran dentro de ella con `ErrorMessage` (§3.4). Prueba en la fase 2: pulsar un toast no cierra la ventana. Los toasts de fondo con una ventana abierta se aceptan como limitación conocida. |
| Dos ventanas abiertas a la vez (asistente + `LoadingModal` del login de Microsoft) como diálogos hermanos se vuelven inertes entre sí. | Regla: si una ventana abre otra, la segunda se monta dentro de la primera. Prueba en la fase 3. Si hay que mover dónde se monta `LoadingModal`, es L-11. |
| Migrar una ventana a `Modal` le añade formas de cerrarse que hoy no tiene. | `dismiss` es obligatorio y cada ventana conserva su forma actual (§4.12). Añadir Esc donde no existe es L-10. |
| Un botón de formulario deja de enviarlo si cambia su `type`. | `type` es obligatorio en `Button` (§3.1): quien migra copia el valor que hace falta y el compilador lo comprueba. |
| La lista remota de errores conocidos (`known-errors.json` en `main`) gana a la copia local cuando el `id` coincide. | El error de ZIP de importación usa un `id` nuevo, que solo existe en la copia local (§5.4). |
| `innerHTML` sobre un nodo que gestiona React (`ModpackDetailsRefactored.tsx:313`) desincroniza el DOM (posibles errores de `removeChild`). Solo inserta una letra, así que no hay riesgo de inyección. | L-01, con permiso del autor. |
| Diffs grandes en archivos de 1000–2000 líneas. | En la versión 1 no se migran los formularios de creadores; en el resto, un commit por pantalla y tipo de cambio. |
| Redefinir `gray`/`blue` cambia el tono de toda la app a la vez. | El cambio es pequeño (`gray-800` `#1f2937` frente a `slate-800` `#1e293b`). Se revisa con capturas antes/después de todas las pantallas en la fase 1. |

### 1.6 Glosario

*   **Token:** nombre de un valor de diseño (`bg-surface` = `#1e293b`).
*   **Ventana emergente:** ventana que se abre encima de la pantalla (confirmar,
    error, importar). `Modal` es el componente que las crea.
*   **Toast:** aviso pequeño que aparece en una esquina y desaparece solo.
*   **Hover:** estado de un elemento cuando el ratón pasa por encima.
*   **Foco / contorno de foco:** el elemento que recibe el teclado y la marca que
    lo señala.
*   **Atrapar el foco:** mientras una ventana está abierta, Tab no sale de ella.
*   **Nombre accesible:** el texto que lee en voz alta el lector de pantalla
    (Narrador en Windows).
*   **Inerte:** parte de la página que no se puede pulsar ni enfocar y que el
    lector de pantalla no lee.
*   **Spinner:** icono que gira mientras algo carga.
*   **Props:** las opciones que recibe un componente de React.
*   **Supresiones de ESLint:** lista de avisos que ya existían y se toleran; los
    nuevos fallan (§8.2).
*   **Modo de bajo consumo:** ajuste del launcher que quita los desenfoques y
    apaga las animaciones hechas con JS.

### 1.7 Preguntas abiertas

*   **P1. Pantallas que no se han visto en la app de escritorio**: instalando,
    instalado, con error, importando un `.mrpack`, cierre del juego con error,
    actualización disponible y límite de descargas. Se revisan en la fase 0
    (§7.2) con la app de escritorio.
*   **P2. Asistente de primer inicio.** ¿Pasa al botón azul de marca o mantiene
    el botón blanco? Se decide al empezar la versión 2.

### 1.8 Recorridos que tienen que funcionar al final

#### R1. Instalar un modpack desde Explorar
*   **Dado**: un jugador en Explorar, en castellano o en inglés.
*   **Cuando**: abre una tarjeta con el teclado (Tab + Enter), pulsa "Instalar"
    y la instalación avanza.
*   **Entonces**: todos los textos salen en su idioma, también los pasos de
    instalación. El botón "Instalar" tiene contraste ≥ 4,5:1 y el mismo azul en
    la tarjeta y en el detalle. En cada paso con Tab, el elemento activo muestra
    el contorno de foco.

#### R2. Un error durante la importación (depende de L-03)
*   **Dado**: un jugador que importa un ZIP dañado.
*   **Cuando**: la importación falla.
*   **Entonces**: ve un mensaje en su idioma que explica qué pasó y qué hacer,
    sin "End of data reached…". La ventana de error se cierra con Esc y el foco
    vuelve a donde estaba.
*   **Sin L-03**: un toast con `errors.failedInstallModpack`, sin el texto
    técnico.

#### R3. Moverse por la app
*   **Dado**: cualquier pantalla del jugador, a 1000×650 o a 1600×900.
*   **Cuando**: el jugador cambia de pantalla.
*   **Entonces**: el título está en el mismo sitio y con el mismo ancho de
    página. Botones, tarjetas e insignias tienen la misma forma y color. Los
    toasts salen abajo a la derecha y no tapan la cabecera.

--------------------------------------------------------------------------------

## 2. Tokens de diseño

### 2.1 Decisiones

*   **Gris base: azulado (`slate`)**, el de la paleta `dark` actual y el fondo
    de la app (§9.1, §9.2).
*   **Unificar en la configuración** (§9.7). En `tailwind.config.js`:
    *   `gray` se redefine con los valores de `slate`, igual que `dark`;
    *   `blue` y `purple` se redefinen con los de `lumina`;
    *   `indigo` no se toca, porque lo usan los botones de Discord.

    Con un solo cambio, las ~1100 clases existentes toman el color definitivo
    sin tocar los 87 archivos. Las clases siguen llamándose `gray-*` o `blue-*`,
    pero ya no son otro tono. Pasar a nombres por función solo se hace en el
    código que se toque por otro motivo.
*   **Botón principal: `lumina-700` con texto blanco** (5,93:1); hover
    `lumina-800` (7,56:1) (§9.3, §9.4).
*   **Nombres por función** para lo nuevo: los componentes comunes y lo que se
    toque usan `bg-surface`, `text-fg-muted`… La escala `lumina-*` se mantiene
    para degradados y tintes (§9.8).

### 2.2 Paleta por función

Abreviaturas de la columna de contraste:
- **app:** sobre `bg-app`;
- **sup.:** sobre `bg-surface`;
- **elev.:** sobre `bg-surface-raised`;
- **hover:** sobre `bg-surface-hover`.

| Token (clase) | Valor | Para qué | Contraste |
|---|---|---|---|
| `bg-app` | `#0f172a` (slate-900) | Fondo de la ventana | — |
| `bg-surface` | `#1e293b` (slate-800) | Tarjetas, barra lateral, ventanas emergentes, toasts | — |
| `bg-surface-raised` | `#334155` (slate-700) | Campos, tarjetas dentro de tarjetas, botón secundario | — |
| `bg-surface-hover` | `#475569` (slate-600) | Hover de lo anterior | — |
| `border-line` | `#334155` (slate-700) | Bordes y separadores | — |
| `border-line-strong` | `#64748b` (slate-500) | Borde de campos, casillas y controles | 3,07 sup. · 3,75 app |
| `text-fg` | `#ffffff` | Texto principal | 17,85 app · 14,63 sup. · 10,35 elev. |
| `text-fg-secondary` | `#cbd5e1` (slate-300) | Texto de apoyo; todo texto apagado sobre superficie elevada | 9,85 sup. · 6,97 elev. · 5,10 hover |
| `text-fg-muted` | `#94a3b8` (slate-400) | Fechas, ayudas, texto pequeño de relleno | 6,96 app · 5,71 sup. (no se usa sobre elev. ni hover) |
| `bg-primary` / `hover:bg-primary-hover` | `#0369a1` / `#075985` (lumina-700/800) | Botón principal, elemento activo de la barra lateral | blanco 5,93 / 7,56 |
| `text-accent` | `#38bdf8` (lumina-400) | Enlaces, iconos de sección | 6,83 sup. · 4,83 elev. |
| `outline-focus` | `#38bdf8` (lumina-400) | Contorno de foco (§2.3) | 8,33 app · 6,83 sup. · 4,83 elev. · 3,54 hover |
| `text-success` / `bg-success-solid` | `#4ade80` / `#15803d` | Texto de éxito / fondo de éxito | 5,94 elev. · blanco 5,02 |
| `text-warning` | `#fbbf24` (amber-400) | Avisos | 6,20 elev. |
| `text-danger` / `bg-danger-solid` / `hover:bg-danger-solid-hover` | `#fca5a5` / `#dc2626` / `#b91c1c` | Texto de error / botón peligroso | 5,46 elev. · blanco 4,83 / 6,47 |

**Fondos tintados** (avisos e insignias de estado): el color sólido al 10 %
de fondo y al 30 % de borde, con el texto del mismo estado. Ejemplo:
`bg-danger-solid/10 border-danger-solid/30 text-danger`. Para información se
usa `lumina-500/10`, `lumina-500/30` y `text-accent`. El borde de marca es
siempre `/30`.

Contrastes del texto sobre su fondo tintado (sobre `bg-surface`):
- error: 7,34:1;
- éxito: 7,67:1;
- aviso: 7,36:1;
- `text-accent` sobre información: 5,89:1;
- `text-fg-secondary` sobre información: 8,51:1.

**Degradados con texto encima** (cabecera del detalle, logo de sustitución):
`from-lumina-700 to-lumina-900`. El blanco da 5,93:1 en el punto más claro.

**Texto e insignias sobre imágenes:** siempre con fondo `bg-app/80` debajo.
Con la imagen en blanco puro, el peor caso, el blanco sigue dando 9,57:1.

**Excepciones permitidas fuera de la paleta:**
- `bg-black/60`: fondo de las ventanas emergentes;
- `from-black/70`: oscurecido de imágenes;
- colores oficiales de marcas de terceros (Microsoft, Discord): se quedan donde
  están en la versión 1;
- el pixel art de `PlayerHeadLoader.tsx`.

### 2.3 Contorno de foco

Una sola regla en `App.css` para toda la app:
`:focus-visible { outline: 2px solid <lumina-400>; outline-offset: 2px; }`

*   Se usa `outline` y no `ring` porque el hueco de `outline-offset` es
    transparente. El contraste se mide contra el fondo real de cada sitio
    (tabla 2.2), sin una variante por superficie. Además, `outline` se ve en el
    modo de alto contraste de Windows y un `ring` no.
*   Solo aparece al usar el teclado (`:focus-visible`).
*   Al ser una regla global, llega a todos los botones, enlaces y campos sin
    tocarlos. Los elementos con `outline-none` / `focus:outline-none` (15 hoy)
    la anulan. En las pantallas de la versión 1 se quita el `outline-none` o se
    pone `focus-visible:outline` al tocarlas.
*   Coste conocido: en WebKitGTK antiguo (Linux) el contorno puede salir
    cuadrado en botones redondeados.

### 2.4 Equivalencias para lo que se toca

Las pantallas de la versión 1 sustituyen sus clases por estas al tocarlas. Lo
que no se toca queda con su nombre viejo, que ya pinta el color correcto
(§2.1).

| Ahora | Pasa a |
|---|---|
| `bg-gray-900`, `bg-dark-900` | `bg-app` |
| `bg-gray-800`, `bg-dark-800`, toast `#1f2937` | `bg-surface` |
| `bg-gray-700`, `bg-dark-700` | `bg-surface-raised` |
| `bg-gray-600`, `bg-dark-600` | `bg-surface-hover` |
| `border-gray-700/800`, `border-dark-700/800` | `border-line` |
| `border-gray-600`, `border-dark-500/600` en campos y controles | `border-line-strong` |
| `text-white` | `text-fg` |
| `text-gray-200/300`, `text-dark-200/300` | `text-fg-secondary` |
| `text-gray-400/500/600`, `text-dark-400/500/600` | `text-fg-muted` (o `text-fg-secondary` sobre superficie elevada) |
| `bg-lumina-500/600`, `bg-blue-500/600` en botones | `Button variant="primary"` |
| `text-lumina-300/400/500`, `text-blue-300/400/500` | `text-accent` |
| `text-red-*`, `text-green-*`, `text-yellow-*`/`amber-*` | `text-danger`, `text-success`, `text-warning` |
| `from-blue-* to-purple-*` | `from-lumina-700 to-lumina-900` |
| `X dark:Y` (las dos tocan la misma propiedad) | solo `Y`, ya traducido |
| `style={{ zIndex: 1000 }}` (`AccountDropdown.tsx:93`) | `z-dropdown` |
| `style={{ zIndex: 9999 }}` (`ModpackScreenshotGallery.tsx:251`) | `z-modal` |

### 2.5 Capas (`z-index`)

Con nombre en `tailwind.config.js`:

| Clase | Valor | Qué va ahí |
|---|---|---|
| `z-sticky` | 10 | Cabeceras fijas, barra lateral |
| `z-dropdown` | 20 | Menús desplegables, autocompletar |
| `z-modal` | 40 | Ventanas emergentes, galería a pantalla completa, asistente |
| `z-toast` | 50 | Toasts (`<Toaster containerStyle={{ zIndex: 50 }}>`, porque `react-hot-toast` usa 9999 por defecto) |

Desaparecen `z-[60]`, `z-[100]`, `z-[9998]`, `z-[9999]`, `z-[10000]` y los
`zIndex` en línea en las pantallas de la versión 1. El orden entre dos ventanas
abiertas a la vez no se resuelve con capas, sino montando la segunda dentro de
la primera (§1.5).

### 2.6 Página y texto

*   **Contenedor de página:** clase `.page` en `App.css` = `max-w-7xl p-6
    space-y-6`, alineado a la izquierda. La usan todas las pantallas del
    jugador. Cuenta deja de usar `max-w-4xl` centrado.
*   **Cabecera de página:** clases `.page-title` (`text-2xl font-bold
    text-fg`) y `.page-subtitle` (`text-fg-secondary`). Es el único `h1` de la
    pantalla. El nombre de usuario de la barra lateral deja de ser `h1`
    (`Sidebar.tsx:134`, `:155`).
*   **Tamaño mínimo de texto:** `text-xs` (12 px). Los `text-[10px]` y
    `text-[11px]` de las pantallas de la versión 1 pasan a `text-xs`.

--------------------------------------------------------------------------------

## 3. Componentes comunes

Viven en `src/components/Common/`, la carpeta que ya existe (el encargo
original la llama `common/`; no se renombra para no mover imports). Cada uno
usa solo tokens y tiene su test en `src/components/Common/__tests__/`.
`Card`, `Badge`, `EmptyState` y la cabecera de página no son componentes, sino
clases de `App.css` (§3.6), porque no tienen lógica (§9.9).

### 3.1 `Button`

| Prop | Tipo | Por defecto | Qué hace |
|---|---|---|---|
| `type` | `'button' \| 'submit'` | **obligatoria** | Igual que en HTML. Es obligatoria para que cada migración diga si el botón envía un formulario; el compilador la exige |
| `variant` | `'primary' \| 'secondary' \| 'danger' \| 'ghost'` | `'primary'` | Color (tabla de abajo) |
| `size` | `'sm' \| 'md'` | `'md'` | Alto 32 / 40 px; texto `text-xs` / `text-sm` |
| `loading` | `boolean` | `false` | Spinner en lugar del icono, desactiva el botón, pone `aria-busy` y mantiene el ancho |
| `icon` | componente de `lucide-react` | — | Icono a la izquierda (16 px, `aria-hidden`) |
| `fullWidth` | `boolean` | `false` | Ocupa todo el ancho |
| resto | atributos de `<button>` | — | Se pasan tal cual |

| Variante | Normal | Hover | Uso |
|---|---|---|---|
| `primary` | `bg-primary text-fg` | `bg-primary-hover` | Acción principal: Instalar, Jugar, Guardar |
| `secondary` | `bg-surface-raised text-fg border border-line-strong` | `bg-surface-hover` | Cancelar, Probar conexión |
| `danger` | `bg-danger-solid text-fg` | `bg-danger-solid-hover` | Borrar, desvincular |
| `ghost` | sin fondo, `text-fg-secondary` | `bg-surface-raised text-fg` | "Ver todo", "Registrarse" |

**Estados:**
- foco: el contorno global (§2.3);
- desactivado: `opacity-50 cursor-not-allowed`, sin hover;
- al pulsar: `active:scale-[0.98]`, que se anula con `motion-reduce:` y con las
  animaciones apagadas.

`.btn-primary`, `.btn-secondary` y `.btn-danger` de `App.css` se pasan a los
mismos colores en la fase 1 para que el código que aún no usa `Button` ya se
vea igual. `.btn-success` y `.btn-warning` no tienen variante propia: sus usos
pasan a `secondary` cuando se toquen.

### 3.2 `IconButton`

| Prop | Tipo | Por defecto | Qué hace |
|---|---|---|---|
| `label` | `string` | **obligatoria** | Va a `aria-label` y a `title`. El compilador la exige |
| `icon` | componente de `lucide-react` | — | El icono (`aria-hidden`) |
| `variant` | `'ghost' \| 'secondary' \| 'danger'` | `'ghost'` | Mismos colores que `Button` |
| `size` | `'sm' \| 'md'` | `'md'` | Zona pulsable de 32 / 40 px |
| `type` | `'button' \| 'submit'` | `'button'` | Casi nunca envía un formulario; si alguno lo hace, se pasa `submit` |

### 3.3 `Modal`

Envuelve `Dialog`, `DialogPanel` y `DialogTitle` de `@headlessui/react` v2
(§9.5, §9.6). Da el foco atrapado, el anuncio como diálogo
(`role="dialog"`, `aria-modal`, título como nombre), la devolución del foco
y el bloqueo del desplazamiento.

| Prop | Tipo | Por defecto | Qué hace |
|---|---|---|---|
| `open` | `boolean` | **obligatoria** | Abierta o cerrada |
| `onClose` | `() => void` | **obligatoria** | Se llama según `dismiss` |
| `dismiss` | `'any' \| 'explicit' \| 'none'` | **obligatoria** | `any`: Esc, X y clic fuera. `explicit`: Esc y X, sin clic fuera. `none`: ni X ni Esc ni clic fuera (progreso, pasos obligatorios) |
| `title` | `string` | **obligatoria** | Título visible y nombre accesible |
| `size` | `'sm' \| 'md' \| 'lg' \| 'full'` | `'md'` | Ancho máximo 384 / 512 / 672 px / pantalla completa (galería) |
| `initialFocus` | `RefObject` | primer elemento | Qué recibe el foco al abrir |
| `footer` | `ReactNode` | — | Botones abajo a la derecha |
| `children` | `ReactNode` | — | Contenido; se desplaza por dentro si no cabe (`max-h-[85vh]`, excepción documentada) |

*   **Cómo se hace `dismiss` con Headless UI:** `Dialog` llama al mismo
    `onClose` con Esc y con el clic fuera, sin decir cuál fue. Por eso:
    *   en `any`, a `Dialog` se le pasa `onClose`;
    *   en `explicit`, se le pasa una función vacía y Esc se gestiona con
        `onKeyDown` en el panel;
    *   en `none`, se le pasa una función vacía y no hay X.

    Cada caso tiene su test.
*   **Aspecto:** fondo `bg-black/60 backdrop-blur-sm` (el modo de bajo consumo
    ya quita el desenfoque); panel `bg-surface border border-line rounded-xl
    shadow-2xl`; capa `z-modal`; X con `IconButton label={t('common.close')}`.
*   **Animación:** un fundido corto, que se anula con "reducir movimiento" y
    con las animaciones apagadas.
*   **Ventanas anidadas:** si una ventana abre otra, la segunda va dentro de la
    primera (§1.5).

### 3.4 `ErrorMessage`

| Prop | Tipo | Por defecto | Qué hace |
|---|---|---|---|
| `title` | `string` | **obligatoria** | Qué ha pasado, en lenguaje del jugador |
| `message` | `string` | — | Qué puede hacer |
| `details` | `string` | — | Texto técnico original, oculto tras "Ver detalles" (`common.showDetails`); se puede seleccionar y copiar |
| `onRetry` | `() => void` | — | Botón "Reintentar" (`common.retry`) |
| `variant` | `'inline' \| 'panel'` | `'inline'` | Línea dentro de una ventana o formulario / bloque centrado (pantalla de error de conexión) |

Usa el fondo tintado de error y `role="alert"`. **Regla:** un error que nace
dentro de una ventana emergente se muestra dentro de ella con `ErrorMessage`,
no con un toast (§1.5). La zona de "Ver detalles" anula el `user-select: none`
global.

### 3.5 `ConfirmDialog` (único)

Se rehace sobre `Modal` y sustituye a `components/ConfirmDialog.tsx` y a
`components/Common/ConfirmDialog.tsx`.

| Prop | Tipo | Por defecto | Qué hace |
|---|---|---|---|
| `open` | `boolean` | **obligatoria** | Abierta o cerrada |
| `title`, `message` | `string` | **obligatorias** | Textos |
| `variant` | `'danger' \| 'default'` | **obligatoria** | `danger`: botón rojo y foco inicial en "Cancelar". `default`: botón principal |
| `onConfirm` | `() => void` | **obligatoria** | Quien lo usa cierra el diálogo aquí si hace falta |
| `onCancel` | `() => void` | **obligatoria** | La llaman "Cancelar", Esc y la X. Quien lo usa cierra aquí |
| `confirmLabel`, `cancelLabel` | `string` | `t('common.confirm')`, `t('common.cancel')` | Textos de los botones (hoy salen "Confirm"/"Cancel" en inglés) |
| `loading` | `boolean` | `false` | Spinner en "Confirmar"; mientras tanto no se puede cerrar |

**El diálogo nunca se cierra solo.** Así se respeta lo que hace hoy cada sitio
que lo usa:
- con el viejo `components/ConfirmDialog`, quien lo usa lo monta y lo desmonta;
- con `Common/ConfirmDialog`, se cerraba solo después de confirmar, y ahora lo
  cierra quien lo usa en su `onConfirm`.

| Sitio | Componente actual | Variante | Quién cierra al confirmar |
|---|---|---|---|
| `Modpacks/ModpackCard.tsx` | viejo | `danger` (hoy `type` por defecto `danger`) | quien lo usa (ya lo hace) |
| `Modpacks/Details/ModpackActions.tsx` | viejo | `danger` | quien lo usa (ya lo hace) |
| `Account/AccountPage.tsx` | `Common/` | según el `variant` actual de cada uso | `onConfirm` añade el cierre que antes hacía el diálogo |
| `Modpacks/Details/Sections/VersionsSection.tsx` | `Common/` | igual | igual |
| `Modpacks/MyModpacksPage.tsx` | `Common/` | igual | igual |
| `Modpacks/PublishedModpacksPage.tsx` | `Common/` | igual | igual |
| `Modpacks/EditModpackForm.tsx`, `PublishModpackForm.tsx` | `Common/` | igual | igual (versión 2: se migran con los formularios; hasta entonces `Common/ConfirmDialog` se mantiene con su API antigua como envoltorio del nuevo) |

Los usos de `variant="warning"` pasan a `default`; el icono de aviso se
mantiene.

### 3.6 Clases comunes en `App.css`

| Clase | Contenido | Sustituye a |
|---|---|---|
| `.card` | `bg-surface border border-line rounded-xl p-4`; sin hover de levantar. `.card-interactive` añade `hover:border-lumina-500/30` y `focus-within:outline` | `.card` actual |
| `.badge` + `.badge-neutral/-brand/-success/-warning/-danger` | `rounded-md px-2 py-0.5 text-xs font-medium` con los fondos tintados | Insignias "Nuevo", MC, modloader, "Actual" |
| `.empty-state` | Bloque centrado: icono `text-fg-muted`, título `text-fg`, texto `text-fg-secondary` | Estados vacíos de Mis Modpacks, Inicio y Capturas |
| `.page`, `.page-title`, `.page-subtitle` | §2.6 | Contenedores y títulos de cada pantalla |

**Insignias vacías:** donde el contenido puede faltar (versión de Minecraft,
modloader), la insignia solo se muestra si hay texto. Es una condición en el
JSX, no un componente.

**Tarjeta que se pulsa con botones dentro** (`ModpackCard`):
- un botón dentro de otro no es válido en HTML, así que el título es el botón
  que abre el detalle;
- su zona pulsable se estira con `after:absolute after:inset-0` para cubrir la
  tarjeta;
- los botones de dentro van después del título en el DOM y con `relative z-10`;
- la tarjeta muestra el contorno con `focus-within`;
- el clic hace lo mismo que ahora.

--------------------------------------------------------------------------------

## 4. Arreglos concretos

Códigos `A-xx` para citarlos en los commits.

**Prioridad:**
- 🔴 se ve roto;
- 🟠 incoherente;
- 🟢 detalle.

La columna **V** dice en qué versión entra (1 o 2).

### 4.1 Toda la app

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-01 | 🔴 | 1 | Botones azules con texto blanco a 2,77–4,10:1 | `.btn-primary` y `.sidebar-item.active` a `lumina-700/800` (fase 1); `Button` en las pantallas de la versión 1 |
| A-02 | 🔴 | 1 | 30 claves de traducción que faltan | §5.2 |
| A-03 | 🟠 | 1 | Dos grises, dos azules, morados | `gray`/`blue`/`purple` redefinidos (§2.1) |
| A-04 | 🟠 | 1 | Dos `ConfirmDialog` | §3.5 |
| A-05 | 🟠 | 1 | Ventanas emergentes distintas y capas hasta `z-[10000]` | `Modal` y §2.5 (§4.12) |
| A-06 | 🟠 | 1 | Toasts de otro gris que tapan la cabecera y quedan debajo de la galería | `position="bottom-right"`, `bg-surface`, `z-toast` |
| A-07 | 🟠 | 1 | Foco con el contorno del navegador | §2.3 |
| A-10 | 🟠 | 2 | SVG de Discord copiado 4 veces | Componente de icono |
| A-11 | 🟢 | 1 | `.card:hover` levanta tarjetas que no se pulsan | `.card` sin hover (§3.6) |
| A-12 | 🟢 | 1 | No se puede copiar el texto de un error | "Ver detalles" de `ErrorMessage` |

### 4.2 Barra lateral (`Layout/Sidebar.tsx`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-20 | 🔴 | 1 | `sidebar.pin`/`unpin` sin traducir (`:235`) y como nombre accesible | `IconButton` + claves (§5.2) |
| A-21 | 🟠 | 1 | Avatar sin nombre accesible | `aria-label={t('sidebar.accountMenu')}` |
| A-22 | 🟢 | 2 | "© 2025" fijo | Año con `{{year}}` |
| A-23 | 🟢 | 2 | Pie cortado mientras se pliega | Ocultar el pie plegado |

### 4.3 Inicio (`Home/HomePage.tsx`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-30 | 🟠 | 1 | A 1600 px tarjetas enormes: tres de las cuatro rejillas (`:245`, `:284`, `:329`) se quedan en 2 columnas | `grid-cols-1 md:grid-cols-2 lg:grid-cols-3 gap-6`, como Explorar (`PublishedModpacksPage.tsx:585`) |
| A-31 | 🟢 | 1 | Insignia "Nuevo" sobre el borde del banner | `.badge` dentro del banner, con `bg-app/80` |
| A-32 | 🟢 | 2 | Pantalla vacía un instante al cambiar de pantalla | Diagnóstico; criterio de salida: al cambiar de pantalla no se ve el fondo vacío |

### 4.4 Explorar (`Modpacks/PublishedModpacksPage.tsx`, `ModpackCard.tsx`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-40 | 🟠 | 1 | La barra dice "Explorar" y la cabecera "Modpacks" | `.page-title` con `t('navigation.explore')` y `t('navigation.exploreDesc')` |
| A-41 | 🟠 | 1 | Cabecera fija distinta de las demás | Mismas clases de título; se mantiene fija con `z-sticky` |
| A-42 | 🟠 | 1 | Recargar sin nombre | `IconButton label={t('modpacks.refresh')}` |
| A-43 | 🟢 | 1 | Logo de sustitución azul→morado | Ya resuelto por `purple` = `lumina` (§2.1) |
| A-44 | 🟠 | 1 | La tarjeta no se abre con teclado (`ModpackCard.tsx:443`) | Patrón de §3.6 |

### 4.5 Detalle de modpack (`ModpackDetailsRefactored.tsx`, `Details/*`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-50 | 🔴 | 1 | "MINECRAFT" sin número e insignia vacía (`Sections/VersionsSection.tsx:173–178`) | `.badge` solo si hay texto |
| A-51 | 🔴 | 1 | Capturas vacía muestra la clave (`Sections/ScreenshotsSection.tsx:22`) | `.empty-state` + `modpacks.noScreenshots` |
| A-52 | 🔴 | 1 | Pasos de instalación sin traducir (`Details/ModpackActions.tsx:270–277`) | §5.2 |
| A-53 | 🔴 | 1 | "v" sola y "Unknown" mientras se importa (`Details/ModpackInfo.tsx:16`, `:49`) | Sin versión no se muestra la fila; sin modloader, "—" |
| A-54 | 🟠 | 1 | Dos azules en "Instalar" | `Button primary` |
| A-55 | 🟠 | 1 | Pestañas con su propio estilo | Tokens; la activa `bg-primary`; `aria-pressed` |
| A-56 | 🟢 | 1 | "v1.0.0" frente a "1.0.0" | Siempre con "v" |
| A-58 | 🟢 | 1 | Cabecera azul→morado | `from-lumina-700 to-lumina-900` |

### 4.6 Mis Modpacks (`Modpacks/MyModpacksPage.tsx`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-60 | 🟠 | 1 | El vacío dice solo "de CurseForge" | Texto nuevo (§5.5) |
| A-61 | 🟠 | 1 | Ventana de importar a `z-[9998]` | `Modal` (§4.12) |
| A-62 | 🟠 | 1 | Toasts en inglés (`:499`, `:548`, `hooks/useModpackValidation.ts:72`) y con el error crudo (`:522`, `:575`, `:626`) | §5.3 y §5.4 |

### 4.7 Cuenta (`Account/AccountPage.tsx`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-70 | 🔴 | 1 | Título "Account" (`:411`) | `.page-title` con `t('navigation.account')` |
| A-71 | 🟠 | 1 | Ancho distinto (`:357`, `:391`) | `.page` |
| A-72 | 🟠 | 1 | "Registrarse" sin aspecto de botón (`:681`) | `Button variant="ghost"` |
| A-73 | 🟠 | 1 | "Not linked" ×4 y toasts en inglés | §5.3 |
| A-74 | 🟠 | 2 | 18 hex fijos | Colores de marcas a un archivo propio |

### 4.8 Ajustes (`Settings/*`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-80 | 🔴 | 1 | Toast `errors.failedToLoadStorageInfo` (`MetaStorageSettings.tsx:31`) | `metaStorage.loadFailed` |
| A-81 | 🟠 | 1 | "Loading..." fijo (`MetaStorageSettings.tsx:48`, `Common/LoadingModal.tsx:15`) | `t('common.loading')` |
| A-82 | 🟠 | 2 | Nombres técnicos ("Estado del Backend"…) | §5.5 |
| A-83 | 🟠 | 1 | Textos fijos (`ProfileEditor.tsx:98`, `:122`, `:150`; `DiscordAuth.tsx:67`) | §5.3 |
| A-84 | 🟢 | 2 | 12 hex fijos (`SettingsPage.tsx`) | Tokens |

### 4.9 Acerca de (`About/AboutPage.tsx`)

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-90 | 🔴 | 1 | Versión fija `0.0.9-alpha.2` (`:10`) | L-04 |
| A-91 | 🟢 | 1 | "Apóyanos" en morado | Ya resuelto por `purple` = `lumina` |

### 4.10 Asistente de primer inicio (`Onboarding/SetupWizard.tsx`), versión 2

A-100 (botones blancos y radios propios, depende de P2), A-101 ("Atrás" sin
nombre; puntos de progreso mudos) y A-102 (azul de Microsoft fijo y
`z-[60]`). En la versión 1 solo cambia lo que llega por la configuración
(§2.1) y el contorno de foco global (§2.3).

### 4.11 Formularios de publicar y editar, versión 2

A-110 (textos y toasts en inglés) y A-111 (clases claras muertas). En la
versión 1 solo se añaden sus claves que faltan (§5.2).

### 4.12 Ventanas emergentes

Inventario completo: 17 ventanas. `RateLimitDialog` ya usa Headless UI. La de
`App.tsx` es la ventana de reinicio (`:381`). La pantalla de error de
conexión (`App.tsx:323–341`) no es una ventana emergente: pasa a
`ErrorMessage variant="panel"` (A-120).

| Código | Archivo | Esc hoy | `dismiss` | V |
|---|---|---|---|---|
| W-01 | `components/Common/ConfirmDialog.tsx` | sí | `explicit` (§3.5) | 1 |
| W-02 | `components/ConfirmDialog.tsx` | sí | se borra (§3.5) | 1 |
| W-03 | `components/Common/LoadingModal.tsx` | no | `none` | 1 |
| W-04 | `components/FailedModsDialog.tsx` | no | `none`* | 1 |
| W-05 | `components/KnownErrorModal.tsx` | sí | `explicit`* | 1 |
| W-06 | `components/UnknownErrorModal.tsx` | sí | `explicit`* | 1 |
| W-07 | `Modpacks/Details/ModpackScreenshotGallery.tsx` | sí | `any`* | 1 |
| W-08 | `Modpacks/IntegrityErrorModal.tsx` | sí | `explicit`* | 1 |
| W-09 | `Modpacks/ModpackValidationDialog.tsx` | no | `none`* | 1 |
| W-10 | `Modpacks/MyModpacksPage.tsx` (importar) | no | `none`* | 1 |
| W-11 | `RateLimitDialog.tsx` | sí (Headless UI) | `any` | 1 |
| W-12 | `UpdateDialog.tsx` | no | `none`* | 1 |
| W-13 | `UsernameRequiredDialog.tsx` | no | `none` | 1 |
| W-14 | `App.tsx:381` (reinicio) | no | `none`* | 1 |
| W-15 | `Modpacks/ProfileOptionsModal.tsx` | no | — | 2 |
| W-16 | `Modpacks/PublishModpackForm.tsx` | no | — | 2 |
| W-17 | `Onboarding/SetupWizard.tsx` | no | — | 2 |

\* Si hoy se cierra pulsando fuera, el valor sube un nivel (`none` →
`explicit` solo si además tiene X; `explicit` → `any`) para conservar lo que
hace. Se comprueba en cada ventana al migrarla y se anota en el commit.

**Añadir Esc a las que hoy no lo tienen es L-10.**

### 4.13 Cambios de lógica: solo con permiso del autor, uno a uno, en commits aparte

| Código | Qué | Por qué toca lógica | V |
|---|---|---|---|
| L-01 | `ModpackDetailsRefactored.tsx:313`: `innerHTML` → JSX | Necesita un estado "logo fallido". `innerHTML` sobre un nodo de React desincroniza el DOM. No hay riesgo de inyección: solo inserta una letra | 1 (si se aprueba) |
| L-02 | Nombre e inicial reales del modpack durante la importación | Hay que pasar el nombre real al estado de importación (`LauncherContext.tsx:1930–1934`) | 2 |
| L-03 | La importación pasa por los errores conocidos (§5.4) | Cambia qué se muestra al fallar una importación | 1 (si se aprueba) |
| L-04 | Versión de Acerca de | Leerla del mismo sitio que la barra lateral, o añadir `AboutPage.tsx` a `release.js` | 1 (si se aprueba) |
| L-05 | Esqueleto de carga en Inicio en lugar de "no hay destacados" | Hay que saber si está cargando | 2 |
| L-06 | `confirm()` de `DiscordAuth.tsx:182` y `MicrosoftAuth.tsx:84` → `ConfirmDialog` | `confirm()` detiene el código y el diálogo no | 2 |
| L-08 | "Reducir movimiento" del sistema también en `AnimationContext.tsx` | Cambia cuándo hay animaciones hechas con JS | 1 (si se aprueba) |
| L-09 | `<html lang>` según el idioma elegido | Toca la inicialización del idioma (`src/i18n/index.ts`) | 1 (si se aprueba) |
| L-10 | Esc en las ventanas que hoy no lo tienen (§4.12) | Añade una forma de cerrar | 2 |
| L-11 | Montar `LoadingModal` dentro del asistente cuando los dos están abiertos | Cambia dónde se monta | 1 si la prueba de la fase 3 lo pide |

L-07 desaparece: con `type` obligatorio en `Button` (§3.1), migrar un botón
conserva lo que hace.

### 4.14 Diálogos y pantallas especiales

| Código | Prio. | V | Qué | Cómo |
|---|---|---|---|---|
| A-120 | 🟠 | 1 | Pantalla de error de conexión en castellano fijo y con el error crudo (`App.tsx:323–341`) | `ErrorMessage variant="panel"` + §5.3 |
| A-121 | 🟠 | 1 | Ventanas W-03 a W-14 | `Modal` (§4.12) |

--------------------------------------------------------------------------------

## 5. Textos y errores

Las traducciones están en `src/locales/es/common.json` y
`src/locales/en/common.json` (1306 claves cada uno, un solo espacio de nombres
`common`).

### 5.1 Reglas

1.  **Reutilizar antes que crear.** Si ya hay una clave con el mismo
    significado, se usa esa (tabla 5.3).
2.  **No se crean espacios de primer nivel nuevos.** Las claves nuevas van en
    los que ya existen para esa pantalla.
3.  **Siempre en los dos idiomas** y en el mismo commit.
4.  **Nada de `t('clave') || 'texto'`.** `t()` devuelve la propia clave si no
    existe, así que la alternativa nunca se usa. Los 7 casos se quitan.
5.  **Nada de texto por defecto en el segundo argumento de `t()`**, porque sale
    igual en los dos idiomas. Se añade la clave.
6.  **Mayúsculas en castellano** (versión 2): en `es`, solo al principio y en
    nombres propios. También en los títulos en castellano de `knownErrors.ts` y
    `known-errors.json`. El inglés no cambia de mayúsculas.

### 5.2 Claves que faltan (las 30)

| Uso actual | Qué se hace |
|---|---|
| `sidebar.pin`, `sidebar.unpin` | Nuevas: "Fijar barra lateral" / "Pin sidebar", "Soltar barra lateral" / "Unpin sidebar" |
| `modpacks.steps.processingManifest` | Pasa a `progress.readingManifest` (existe) |
| `modpacks.steps.downloadingMods` | Pasa a `progress.preparingModDownloads` (existe) |
| `modpacks.steps.installingModloader` | Pasa a `progress.installingModLoader` (existe) |
| `modpacks.steps.finalizing` | Pasa a `progress.finalizing` (existe) |
| `modpacks.steps.downloadingManifest` | Nueva `progress.downloadingManifest`: "Descargando información del modpack…" / "Downloading modpack information…" |
| `modpacks.steps.downloadingOverrides` | Nueva `progress.downloadingOverrides`: "Descargando archivos del modpack…" / "Downloading modpack files…" |
| `modpacks.steps.extractingOverrides` | Nueva `progress.extractingOverrides`: "Copiando archivos del modpack…" / "Copying modpack files…" |
| `modpacks.steps.complete` | Nueva `progress.complete`: "Instalación completada" / "Installation complete" |
| `modpacks.screenshots.noScreenshots` | Conflicto: `modpacks.screenshots` ya es un texto y no puede tener hijos. Se usa `modpacks.noScreenshots`, que ya existe en `en`; se añade en `es`: "Este modpack no tiene capturas" |
| `publishModpack.messages.failedCreateZip` | Pasa a `errors.failedCreateZip` (existe) |
| `profileOptions.images` | Nueva: "Imágenes personalizadas" / "Custom images" |
| `errors.failedToLoadStorageInfo` | Pasa a nueva `metaStorage.loadFailed`: "No se pudo leer el espacio usado" / "Could not read storage usage" |
| `auth.confirmSignOutMicrosoft` | Nueva: "¿Cerrar la sesión de Microsoft?" / "Sign out of Microsoft?" |
| `auth.signOutFailed` | Nueva: "No se pudo cerrar la sesión" / "Could not sign out" |
| `settings.edit` | Pasa a `common.edit` (existe) |
| `errors.downloadCorrupt` | Nueva: "Descarga dañada" / "Corrupted download" |
| `modpacks.updateFailed` | Nueva: "No se pudo actualizar el modpack" / "Could not update the modpack" |
| `auth.signInMicrosoft`, `auth.authenticated`, `auth.confirmUnlinkDiscord`, `auth.discordUnlinked`, `auth.discordUnlinkFailed` | Existen en `en`; se añade `es` |
| `publishedModpacks.auth.joinServer.descriptionCta`, `.refreshButton`, `publishedModpacks.auth.communityComingSoon.title`, `.description`, `.descriptionPartners` | Existen en `en`; se añade `es` |

### 5.3 Textos fijos en las pantallas de la versión 1

| Archivo y línea | Texto | Clave |
|---|---|---|
| `Account/AccountPage.tsx:411` | "Account" | `navigation.account` (existe) |
| `Account/AccountPage.tsx:508/551/600/643` | "Not linked" | Nueva `auth.notLinked`: "Sin vincular" / "Not linked" |
| `Account/AccountPage.tsx:291` | 'Failed to sign out' | `auth.signOutFailed` (§5.2) |
| `Account/AccountPage.tsx:330` | `Failed to unlink ${provider} account` | Nueva `auth.unlinkFailed` con `{{provider}}` |
| `Account/AccountPage.tsx:344` | 'Account deleted successfully' | `auth.accountDeleted` (existe) |
| `Account/AccountPage.tsx:347/351` | 'Failed to delete account' | `auth.deleteAccountFailed` (existe) |
| `Account/AccountPage.tsx:314/464/529/575/621` | `t('auth.cannotUnlinkOnlyProvider') \|\| …` | Se quita `\|\| …` |
| `Layout/AccountDropdown.tsx:279` | "Sign In" | `auth.signIn` (existe) |
| `Layout/AccountDropdown.tsx:116` | `error.message` crudo | `errors.failedLogin` (existe) |
| `Modpacks/MyModpacksPage.tsx:499` | 'Failed to open file dialog' | Nueva `myModpacks.fileDialogFailed` |
| `Modpacks/MyModpacksPage.tsx:548`, `hooks/useModpackValidation.ts:72` | 'Failed to validate modpack' | `errors.failedValidateModpack` (existe) |
| `Modpacks/PublishedModpacksPage.tsx:370` | 'Failed to refresh status' | `errors.failedRefreshStatus` (existe) |
| `Modpacks/Details/Sections/VersionsSection.tsx:50` | `t(…) \|\| 'Failed to load versions'` | Se quita `\|\| …` |
| `Modpacks/Details/ModpackScreenshotGallery.tsx:146/172` | "Página anterior", "Página siguiente" | Nuevas `common.previous`, `common.next` |
| `Modpacks/ModpackCard.tsx:607` | title="Profile Options" | `profileOptions.title` (existe) |
| `Modpacks/Details/ModpackInfo.tsx:16` | 'Unknown' | Se quita (A-53) |
| `Settings/DiscordAuth.tsx:67` | "Autoriza Discord en tu navegador…" (castellano fijo) | Nueva `auth.discordAuthorizeInBrowser` |
| `Settings/MicrosoftAuth.tsx:99` | `t('auth.signOutFailed') \|\| …` | Se quita `\|\| …` |
| `Settings/MetaStorageSettings.tsx:48`, `Common/LoadingModal.tsx:15` | "Loading..." | `common.loading` (existe) |
| `Settings/ProfileEditor.tsx:122`, `:98`, `:150` | "Display Name", "Profile", `settings.edit` | Nuevas `settings.displayNamePlaceholder`, `settings.profileImageAlt`; `common.edit` |
| `Common/ConfirmDialog.tsx` | 'Confirm', 'Cancel' por defecto | `common.confirm`, `common.cancel` (existen) |
| `App.tsx:329`, `:335` | "Error de Conexión", "Reintentar" | Nuevas `errors.connectionTitle`, `common.retry` |
| `contexts/LauncherContext.tsx:1136` | `t('errors.downloadCorrupt', 'Descarga Corrupta')` | Se quita el texto por defecto (§5.2) |
| `contexts/LauncherContext.tsx:1930`, `:1934` | 'Preparing import...', `Importing ${name}...` | `progress.preparing` (existe) y nueva `myModpacks.importing.named` con `{{name}}` |

Claves nuevas para accesibilidad: `sidebar.accountMenu` ("Menú de la cuenta"
/ "Account menu"), `common.showDetails` ("Ver detalles" / "Show details") y
`common.copy` ("Copiar" / "Copy").

### 5.4 Errores para el jugador

**Lo que ya hay:** `src/utils/knownErrors.ts` reconoce errores por patrones y
da título y solución en los dos idiomas.
- Lee `known-errors.json` de la rama `main` en GitHub y lo combina con una copia
  local: **si un `id` está en la lista remota, gana la remota**
  (`knownErrors.ts:220–222`), y la local solo añade los `id` que la remota no
  tiene.
- `LauncherContext.tsx:932` la usa para los errores de instalación y abre
  `KnownErrorModal`.

**El fallo:** la importación de un ZIP no pasa por ahí. `MyModpacksPage.tsx:575`
y `:626` hacen `toast.error(error.message)`, y por eso sale "End of data
reached (data length = …). Corrupted zip ?". La entrada que ya existe para ZIP
dañados (`eocd`) no sirve aquí por dos motivos:
- no reconoce ese texto;
- dice "El archivo descargado está corrupto. Haz clic en Reintentar", y el ZIP
  lo ha elegido el jugador, así que reintentar no sirve.

**Propuesta:**
1.  **Regla general (versión 1, sin permiso):** ningún `toast.error` recibe
    `error.message` sin procesar. Usa una clave, como mucho con `{{error}}`
    dentro de una frase que explique qué pasó. En `MyModpacksPage.tsx:575/626`
    el toast pasa a `errors.failedInstallModpack`.
2.  **L-03 (con permiso):**
    *   entrada nueva `import_zip_corrupt` en la copia local de
        `knownErrors.ts`, con los patrones `end of data reached`,
        `corrupted zip`, `could not find eocd` e `invalid zip archive`;
    *   sin reintento (`canRetry: false`, `isAutoRetryable: false`);
    *   texto: "ZIP dañado" / "El ZIP elegido está dañado o incompleto.
        Descárgalo de nuevo o elige otro archivo." (en inglés: "Damaged ZIP" /
        "The selected ZIP is damaged or incomplete. Download it again or pick
        another file.");
    *   como ese `id` no existe en la remota, llega con la versión;
    *   en la importación, si `matchKnownError` reconoce el error, se abre
        `KnownErrorModal` como en la instalación. Para que `eocd` no gane en la
        importación, la búsqueda de la importación mira primero
        `import_zip_corrupt`.

### 5.5 Textos que cambian (solo los de la versión 1)

| Clave | `es` ahora → nuevo | `en` ahora → nuevo |
|---|---|---|
| Estado vacío de Mis Modpacks | "Importa un modpack de CurseForge para comenzar" → "Importa un modpack de CurseForge o Modrinth para empezar" | "…from CurseForge…" → "Import a CurseForge or Modrinth modpack to get started" |
| `update.screenshots.noScreenshots` | "No hay screenshots disponibles" → "No hay capturas disponibles" | sin cambio |

Los nombres técnicos de Ajustes ("Estado del Backend" → "Conexión con
LuminaKraft", "Almacenamiento Meta" → "Archivos compartidos del juego") y
las ~185 mayúsculas al estilo inglés pasan a la versión 2.

--------------------------------------------------------------------------------

## 6. Accesibilidad

Objetivo: WCAG 2.1 AA en las pantallas del jugador.

### 6.1 Contraste

*   **Mínimos:** texto normal 4,5:1; texto grande (24 px, o 18,66 px en
    negrita) 3:1; controles e iconos que informan 3:1.
*   **Cómo se cumple:** tokens de §2.2 y regla "texto apagado nunca sobre
    superficie elevada".
*   **Texto sobre imágenes:** siempre con un fondo oscuro debajo (§2.2).
*   **Excepciones aceptadas:** botones desactivados y logotipos de terceros.

### 6.2 Foco y teclado

*   Contorno global de §2.3. En las pantallas de la versión 1 no queda ningún
    `outline-none` sin sustituto.
*   El orden de Tab sigue el orden visual; nada de `tabIndex` mayor que 0.
*   Todo lo pulsable es `<button>` o `<a>`. Los `div` con `onClick` de las
    pantallas de la versión 1 pasan a botón o al patrón de tarjeta (§3.6).
*   Las pestañas del detalle son botones con `aria-pressed`.

### 6.3 Nombres y lector de pantalla

*   Botones de solo icono: `IconButton`.
*   Imágenes que informan, con `alt` traducido; las decorativas, con `alt=""`.
*   Ventanas emergentes: las da `Modal`.
*   Avisos: `react-hot-toast` ya los anuncia; `ErrorMessage` usa
    `role="alert"`.
*   Un solo `h1` por pantalla (§2.6).

### 6.4 Movimiento reducido

*   **Ya hay:** `App.css:40` acorta las animaciones y transiciones de CSS
    cuando el sistema pide reducir movimiento.
*   **El modo de bajo consumo** quita los desenfoques en CSS (`App.css:51–57`)
    y, junto con "Habilitar animaciones", apaga las animaciones hechas con JS
    (`AnimationContext.tsx:32`).
*   **Falta (L-08):** que `AnimationContext.tsx` también respete la preferencia
    del sistema.
*   **En lo nuevo:** el efecto al pulsar de `Button` y el fundido de `Modal` se
    anulan con `motion-reduce:` y con las animaciones apagadas.

### 6.5 Versión 2

- barra de progreso con `role="progressbar"`;
- asociar las 80 etiquetas de formulario (hoy solo 6 `htmlFor`);
- tamaño mínimo de pulsación en toda la app;
- prueba completa con el Narrador.

--------------------------------------------------------------------------------

## 7. Plan por fases (versión 1)

### 7.1 Reglas

*   La app funciona al final de cada fase y de cada commit.
*   **Un commit, un tipo de cambio:**
    - `chore(tooling):` herramientas;
    - `feat(ui):` componentes nuevos;
    - `refactor(ui):` pantalla pasada a tokens y componentes;
    - `fix(i18n):` textos y claves;
    - `fix(a11y):` accesibilidad;
    - `test:` tests.

    El cuerpo del commit cita los `A-xx` que cierra.
*   **Los `L-xx` van en su propio commit `fix:`** y solo con permiso del autor
    para ese `L-xx`.
*   **Antes de cada commit:** `npm run lint` y `npm run test`. No se toca
    `src-tauri/`.
*   **Al final de cada fase:**
    - capturas antes/después en `docs/design/capturas/<fase>/`;
    - un `.exe` nuevo para probar;
    - esperar el visto bueno del autor para pasar a la siguiente.
*   **Sin push.**

### 7.2 Fases

#### Fase 0 · Barandillas (sin cambios visibles)

| Paso | Archivos | Commit |
|---|---|---|
| 0.1 Reglas de ESLint con supresiones de lo que ya existe (§8.2) | `eslint.config.js`, `eslint-suppressions.json` (nuevo) | `chore(tooling): guard design tokens and texts with ESLint` |
| 0.2 Comprobador de claves i18n, dentro de `lint`. Para que pase, antes se añaden las 30 claves que faltan (§5.2, A-02) | `scripts/check-i18n-keys.js` (nuevo), `package.json`, `src/locales/*/common.json` y los archivos que usaban claves inexistentes | `fix(i18n): add the 30 missing translation keys` y `chore(tooling): check that every i18n key exists` |
| 0.3 Capturas de "antes" de las pantallas del jugador (navegador a 1000×650 y 1600×900) y, con la app de escritorio, de las pantallas de P1 | `docs/design/capturas/antes/` | `docs: add baseline screenshots for the visual pass` |

#### Fase 1 · Paleta y capas

| Paso | Archivos | Commit |
|---|---|---|
| 1.1 `gray` = slate, `blue` y `purple` = lumina; tokens por función; capas con nombre | `tailwind.config.js` | `feat(ui): unify grays and blues and add semantic tokens` (A-03, A-43, A-91) |
| 1.2 Contorno de foco global; `.btn-*` y `.sidebar-item.active` a `lumina-700/800`; `.card` sin hover de levantar; clases nuevas de §3.6; hex de `App.css` (`.unsaved-changes-pulse` → `danger-solid`, `.animate-shimmer` → `lumina`) | `src/App.css` | `fix(a11y): brand focus outline and AA primary buttons` (A-01, A-07, A-11) |
| 1.3 Toasts abajo a la derecha, `bg-surface`, `z-toast` | `src/App.tsx` | `refactor(ui): move toasts to the bottom right` (A-06) |

#### Fase 2 · Componentes

| Paso | Archivos | Commit |
|---|---|---|
| 2.1 `Button`, `IconButton` + tests | `src/components/Common/Button.tsx`, `IconButton.tsx`, tests | `feat(ui): add Button and IconButton` |
| 2.2 `Modal` + tests (los tres `dismiss`, foco que vuelve, toast pulsado que no la cierra) | `src/components/Common/Modal.tsx`, test | `feat(ui): add accessible Modal on Headless UI` |
| 2.3 `ErrorMessage` + test | `src/components/Common/ErrorMessage.tsx`, test | `feat(ui): add ErrorMessage` |
| 2.4 `ConfirmDialog` único (§3.5); se borra `components/ConfirmDialog.tsx` | `Common/ConfirmDialog.tsx`, sitios de la tabla de §3.5, test | `refactor(ui): merge the two ConfirmDialog components` (A-04, W-01, W-02) |

#### Fase 3 · Ventanas emergentes

W-03 a W-14 a `Modal`, una por commit (`refactor(ui):`), conservando cómo se
cierran (§4.12). Incluye la prueba asistente + login (§1.5).

#### Fase 4 · Pantallas del jugador, de más a menos vista

Por pantalla, primero `fix(i18n):` y luego `refactor(ui):`:
1.  Barra lateral y menú de cuenta (A-20, A-21; `zIndex` de
    `AccountDropdown`); error de conexión (A-120).
2.  Explorar y tarjeta (A-40–A-44).
3.  Detalle (A-50–A-58).
4.  Inicio y Mis Modpacks (A-30, A-31, A-60–A-62).
5.  Cuenta (A-70–A-73).
6.  Ajustes (A-80, A-81, A-83).
7.  Acerca de (A-91).

Las claves de §5.2 que usan pantallas de la versión 2 (formularios) se añaden
en el commit de i18n de la pantalla más cercana.

#### Fase 5 · Cambios de lógica aprobados

Los `L-xx` de la versión 1 que el autor apruebe: L-01, L-03, L-04, L-08,
L-09 y, si la prueba lo pide, L-11. Uno por commit.

### 7.3 Lo que puede salir mal

Ver §1.5. Además:
- las pantallas que solo funcionan con Tauri (instalar, importar, errores) se
  prueban en la app de escritorio con un `.mrpack`, no en el navegador;
- el `.exe` compilado en local usa el Supabase local (§8.4).

--------------------------------------------------------------------------------

## 8. Cómo se comprueba

### 8.1 En cada commit

| Comprobación | Comando | Debe dar |
|---|---|---|
| Lint (incluye las reglas de diseño y las claves i18n) | `npm run lint` | Sin errores y sin avisos nuevos |
| Tests | `npm run test` | Todo en verde |
| Tipos | `npx tsc --noEmit` | Sin errores (comprueba `type` y `label` obligatorios) |

### 8.2 Barandillas

**ESLint** (`eslint.config.js`). Ya se ejecuta en cada commit, y la versión
instalada (9.39) trae las **supresiones masivas**:
- `eslint --suppress-all` guarda en `eslint-suppressions.json` los fallos que
  ya existen;
- a partir de ahí, solo fallan los nuevos;
- `eslint --prune-suppressions` baja la lista cuando se arreglan.

Sustituye al script propio con línea base (§9.10). Las reglas van con
`no-restricted-syntax`, nivel `error`:

| Regla | Qué detecta | Excepciones |
|---|---|---|
| `z-index arbitrario` | Cadenas con `z-[` y `zIndex:` en objetos de estilo | — |
| `hex en componentes` | Cadenas con `#rgb`/`#rrggbb` en `.tsx` | `PlayerHeadLoader.tsx` |
| `t() con alternativa` | `t(...) \|\| …` y `t('clave', 'texto')` | — |
| `error crudo en toast` | `toast.*(x.message)` y `toast.*(String(x))` | — |
| `texto fijo en JSX` | Texto con letras escrito directamente en JSX | Supresiones de lo existente fuera de la versión 1 |

**Límites de las supresiones:**
- ESLint cuenta las supresiones por archivo y por regla. Todas las reglas de
  diseño son la misma (`no-restricted-syntax`), así que dentro de un archivo
  con fallos antiguos, arreglar uno puede tapar uno nuevo. Por eso cada
  `refactor(ui):` también se revisa a mano.
- Cuando se arregla algo, `npm run lint` falla con "suppressions left that do
  not occur anymore". Hay que ejecutar
  `npx eslint . --ext ts,tsx --prune-suppressions` y añadir
  `eslint-suppressions.json` al mismo commit.

**Comprobador de claves i18n** (`scripts/check-i18n-keys.js`): busca todas
las llamadas `t('clave')` de `src/` y falla si la clave no existe en `es` o
en `en`. Se ejecuta dentro de `npm run lint`.

**Lo que no vigila ninguna máquina** y se revisa a mano en cada
`refactor(ui):`:
- texto apagado sobre superficie elevada;
- nombres de clase montados por partes (`` `bg-${x}` ``);
- el `.css`.

### 8.3 Tests de los componentes

| Componente | Comprueba |
|---|---|
| `Button` | Variantes; `loading` desactiva, pone `aria-busy` y no llama a `onClick`; respeta `type` |
| `IconButton` | `aria-label` y `title` iguales a `label`; icono `aria-hidden` |
| `Modal` | `role="dialog"`, `aria-modal` y el título como nombre. Con `any`: Esc y clic fuera cierran. Con `explicit`: Esc cierra y el clic fuera no. Con `none`: nada cierra y no hay X. El foco vuelve al botón que la abrió |
| `ConfirmDialog` | Textos por defecto traducidos; en `danger` el foco empieza en "Cancelar"; Esc llama a `onCancel`; no se cierra solo |
| `ErrorMessage` | `role="alert"`; los detalles están ocultos hasta pulsar; "Reintentar" llama a `onRetry` |

Los tests que ya existen siguen pasando sin cambiar lo que comprueban.

### 8.4 Capturas y `.exe`

*   **Capturas:** en `docs/design/capturas/<fase>/`, con nombre
    `<pantalla>-<estado>-<ancho>.png`, iguales antes y después.
*   **Dónde se hacen:**
    *   las pantallas que funcionan sin Tauri, en el navegador (`npm run dev`);
    *   las que necesitan Tauri, en la app de escritorio.
*   **`.exe` por fase:** `npm run tauri:build` con `VITE_SUPABASE_URL` y
    `VITE_SUPABASE_ANON_KEY` del Supabase local en el entorno, porque
    `vite build` no lee `.env.development`.
    *   Ese `.exe` solo carga modpacks en un equipo con el Supabase local
        arrancado.
    *   Para otra persona hace falta su propio Supabase local o una versión
        oficial (CI con las claves de producción).

### 8.5 Comprobación final de la versión 1

1.  `npm run lint` y `npm run test` en verde.
2.  Las 14 ventanas de la versión 1 usan `Modal`.
3.  R1, R2 (si L-03) y R3 hechos a mano en la app de escritorio, en
    castellano y en inglés.
4.  `/egm:egm-drift-report docs/design/` para comprobar que código y
    documento coinciden.

--------------------------------------------------------------------------------

## 9. Alternativas descartadas

### 9.1 Gris neutro (`gray`) como base
*   **A favor:** es el que más usos tiene.
*   **En contra:** el fondo de toda la app ya es azulado; cambiarlo es lo más
    visible y se acerca a un rediseño. El azul de marca combina peor con un
    gris neutro.
*   **Motivo:** se conserva el aspecto que el jugador conoce. Lo eligió el
    autor.

### 9.2 Grises propios ajustados a mano
*   **A favor:** se podría haber elegido un texto apagado que también llegue a
    4,5:1 sobre superficie elevada.
*   **En contra:** todos los valores habría que elegirlos y probarlos desde
    cero, y la app cambiaría de aspecto entera.
*   **Motivo:** coste y riesgo de contraste nuevo. El precio es la regla del
    texto apagado. Lo eligió el autor.

### 9.3 Botón principal de azul vivo con texto oscuro
*   **A favor:** `lumina-500` con texto `dark-900` (6,44:1) destaca más.
*   **En contra:** cambian todos los botones principales a texto oscuro.
*   **Motivo:** menos cambio visible con `lumina-700` y texto blanco (5,93:1).
    Lo eligió el autor.

### 9.4 Mantener `lumina-600` con texto blanco
*   **En contra:** da 4,10:1, que solo vale para texto grande.
*   **Motivo:** no cumple O5.

### 9.5 `<dialog>` nativo para `Modal`
*   **En contra:** se muestra por encima de cualquier `z-index` (los toasts
    quedarían debajo); el foco no queda atrapado del todo; depende del motor
    web de cada sistema.
*   **Motivo:** Headless UI ya está instalado y lo da hecho. Lo eligió el
    autor.

### 9.6 `Modal` hecho a mano
*   **En contra:** atrapar el foco bien tiene muchos casos raros.
*   **Motivo:** queda como salida si Headless UI falla en las pruebas de la
    fase 2.

### 9.7 Migrar las ~1100 clases a nombres por función una a una
*   **A favor:** las clases dirían la verdad (`bg-surface` en lugar de
    `bg-gray-800`).
*   **En contra:**
    *   hay que tocar 87 archivos;
    *   durante semanas convivirían tres azules;
    *   los formularios de 2000 líneas generarían diffs enormes.
*   **Motivo:** redefinir `gray`/`blue`/`purple` en la configuración da el
    mismo color con un solo cambio. Los nombres por función se aplican solo
    donde se toca.

### 9.8 Quedarse con las escalas numeradas (`dark-700`, `lumina-600`) sin nombres por función
*   **A favor:** ningún nombre nuevo que aprender.
*   **En contra:** el nombre no dice para qué sirve el color, que es lo que
    produjo la mezcla actual.
*   **Motivo:** los nombres por función se mantienen para lo nuevo.

### 9.9 `Card`, `Badge`, `EmptyState` y `PageHeader` como componentes
*   **En contra:** no tienen lógica. Cada uno añade un archivo, un test y una
    API que mantener.
*   **Motivo:** clases de `App.css`, como `.page` (§3.6).

### 9.10 Script propio de comprobación con línea base
*   **En contra:** reinventa lo que ESLint 9 ya trae (`no-restricted-syntax` y
    supresiones masivas), y necesita su propio archivo de línea base, opciones
    y tests.
*   **Motivo:** ESLint para las reglas y un script pequeño solo para las claves
    i18n.

### 9.11 Sustituir `theme.colors` en lugar de usar `extend`
*   **A favor:** `gray`, `blue` y similares dejarían de existir al compilar.
*   **En contra:** las clases que no existen no dan error, simplemente no
    pintan nada, y romperían en silencio cientos de usos.
*   **Motivo:** con `gray`/`blue` redefinidos, esas clases ya son correctas.

### 9.12 Errores dentro de ventanas como toasts
*   **En contra:** con Headless UI los toasts quedan inertes mientras hay una
    ventana abierta.
*   **Motivo:** `ErrorMessage` dentro de la ventana (§3.4).

--------------------------------------------------------------------------------

## 10. Versión 2

*   **Limpieza:**
    *   borrar la escala `dark`, `darkMode: 'class'` y el `class="dark"` de
        `index.html`;
    *   quitar las 628 variantes `dark:` (con un codemod) y las clases claras
        muertas;
    *   renombrar `gray-*`/`blue-*` a nombres por función;
    *   borrar `.btn-*`.
*   **Escalas:** radios (`rounded-md/lg/xl/full`) y sombras (`shadow-lg`,
    `shadow-2xl`).
*   **Pantallas y ventanas:**
    *   formularios de publicar y editar (A-110, A-111, W-15, W-16);
    *   asistente (A-100–A-102, W-17, P2).
*   **Textos:**
    *   mayúsculas en castellano (§5.1, regla 6);
    *   nombres técnicos de Ajustes;
    *   A-22, A-23, A-32, A-82, A-84.
*   **Marcas de terceros:** colores en un archivo propio, icono de Discord
    (A-10, A-74).
*   **Accesibilidad:** §6.5.
*   **Cambios de lógica:** L-02, L-05, L-06, L-10.
*   **Quitar `styled-components`** de `PlayerHeadLoader.tsx` y sus `id`
    repetidos.

--------------------------------------------------------------------------------

*Drafted with EGM*
