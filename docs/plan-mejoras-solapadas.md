# Plan: mejoras 🟡 que también están en la lista de 9

> **Estado:** las 4 están hechas (2026-11-29). Decisión tomada en la 7: "Importar ZIP" sigue visible para todos.

Estas cuatro mejoras del informe (🟡) coinciden con `docs/pendientes-mejoras.md`. Esa lista dice que primero va el plan y que no se toca nada hasta tu OK, así que **no están hechas**.

**Coste estimado:** las 4 juntas son una sesión mediana (unas 2-3 h de trabajo y pruebas). La 9 es la más cara y la más arriesgada.

## Orden propuesto

### 1. Mejora 7 / 🟡-18: ocultar las funciones de creador a los jugadores (pequeña)

- **Qué:** quitar "Modpacks publicados" del menú y el botón "Importar ZIP" si `userPermissions.canManage` es falso.
- **Archivos:**
  - `src/components/Layout/Sidebar.tsx:64` (entrada del menú);
  - `src/App.tsx:191-213` (navegación a esa sección);
  - `src/components/Modpacks/MyModpacksPage.tsx:826` (botón Importar);
  - permisos en `src/contexts/LauncherContext.tsx:27-32`.
- **Riesgo:** bajo. Si los permisos tardan en cargar, el menú aparecería un momento más tarde para los creadores.
- **Decisión que necesito:** ¿la importación de ZIP también se oculta para los jugadores, o la dejas (sirve para jugar packs propios)?

### 2. Mejora 6 / 🟡-2: RAM automática según el equipo (pequeña)

- **Qué:**
  - por defecto, la mitad de la RAM del PC, entre 2 GB y 8 GB, en lugar de 4096 MB fijos;
  - si el jugador ya eligió un valor, no se toca;
  - si su elección no cabe en el equipo, se le avisa con un mensaje en vez de cambiarla sin decir nada.
- **Archivos:**
  - `src/services/launcherService.ts:119` (valor por defecto);
  - `src/services/launcherService.ts:139-146` (migración);
  - el comando de Rust que ya lee la RAM del sistema (`src-tauri/src/main.rs:838`, usa `sysinfo`).
- **Riesgo:** bajo. Solo cambia el valor inicial de los jugadores nuevos.

### 3. Mejora 8 / 🟡-15: tokens de Microsoft en el llavero del sistema (mediana)

- **Qué:** guardar los tokens con el crate `keyring` (Administrador de credenciales en Windows) en vez de en `localStorage`. Al arrancar, se migran solos los que ya existan.
- **Archivos:**
  - `src/services/launcherService.ts:72-175` (los ajustes se guardan enteros en `LuminaKraftLauncher_settings`, tokens incluidos);
  - `src/services/authService.ts:442-460`;
  - dos comandos nuevos en Rust;
  - `src-tauri/Cargo.toml`.
- **Riesgo:** medio.
  - En Linux sin llavero (algunos escritorios ligeros) hay que volver a `localStorage`.
  - Si la migración falla, el jugador tendría que iniciar sesión otra vez. Eso se puede probar sin cuenta real (unverified hasta probarlo con `npm run tauri:dev-stable`).

### 4. Mejora 9 / 🟡-9: elegir la carpeta de datos (grande)

- **Qué:** un ajuste "Carpeta del launcher". Ahora la ruta `%APPDATA%\LKLauncher` está escrita en unos 15 sitios de Rust.
- **Archivos:**
  - `src-tauri/src/filesystem.rs`, `meta.rs`, `launcher.rs` y `main.rs` (todos usan `dirs::data_dir().join("LKLauncher")`);
  - la página de ajustes.
- **Riesgo:** alto.
  - Hay que mover o copiar instancias de varios GB.
  - Las rutas guardadas en `instance.json` cambian.
  - Si se corta a mitad, la instalación podría quedar a medias.
- **Antes, lo barato:** comprobar si de verdad falla con una cuenta de Windows con tilde (unverified). Crea un usuario de Windows "José", instala el modpack y ábrelo. Si funciona, esta mejora puede esperar.

## Lo que necesito de ti

1. OK al orden (o cámbialo).
2. Respuesta a la decisión de la mejora 7 (ocultar o no la importación de ZIP).
