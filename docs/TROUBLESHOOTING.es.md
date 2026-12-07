# LKLauncher - Guía de Solución de Problemas

> **Nota:** El launcher ahora detecta automáticamente estos errores y muestra las soluciones directamente en la app.

## El juego se ha cerrado

**Error patterns:** `^game_crashed$`

**Solución:**

Minecraft se ha cerrado de forma inesperada. Suele deberse a poca RAM, a drivers gráficos desactualizados o a un conflicto entre mods.

1. Vuelve a intentarlo: a veces es algo puntual
2. Revisa la RAM asignada al modpack en sus ajustes
3. Actualiza los drivers de la tarjeta gráfica
4. Si se repite, abre la carpeta de la instancia y envía a soporte el último archivo de 'crash-reports'

---

## Actualización necesaria

**Error patterns:** `modpack_outdated`

**Solución:**

Se ha publicado una nueva versión de este modpack. Tienes que actualizarlo antes de jugar para que tus mods coincidan con los del servidor.

Cierra esta ventana y pulsa 'Actualizar'.

---

## Actualización sin terminar

**Error patterns:** `update_incomplete`

**Solución:**

La última actualización de este modpack se canceló o falló a medias, así que tiene mods de dos versiones. Así no se puede abrir.

Abre las opciones del modpack y pulsa «Reinstalar modpack» («Reparar» solo arregla Minecraft, no los mods). Tus mundos se conservan.

---

## Microsoft no disponible

**Error patterns:** `microsoft_auth_unavailable`

**Solución:**

No se pudo contactar con Microsoft para renovar tu sesión, así que no se ha abierto el juego. Tu cuenta sigue conectada.

Revisa tu conexión y pulsa Jugar de nuevo en unos minutos, o cambia al modo offline.

---

## Sesión de Microsoft caducada

**Error patterns:** `microsoft_session_expired`

**Solución:**

No se pudo renovar tu sesión de Microsoft, así que no se ha abierto el juego (el servidor te expulsaría).

1. Ve a Ajustes y cierra sesión en tu cuenta de Microsoft
2. Vuelve a iniciar sesión con Microsoft
3. Pulsa Jugar de nuevo

Si sigue pasando, revisa tu conexión a internet.

---

## No se puede conectar con CurseForge

**Error patterns:** `curseforge api`

**Solución:**

No se pudo descargar la lista de mods de CurseForge, así que no se ha instalado ni cambiado nada.

1. Revisa tu conexión a internet
2. Espera un minuto y haz clic en 'Reintentar'
3. Si sigue fallando, CurseForge puede estar caído: inténtalo más tarde

---

## Descarga corrupta

**Error patterns:** `could not find eocd`, `invalid zip archive`, `zip.*corrupt`

**Solución:**

El archivo descargado está corrupto o incompleto.

1. Haz clic en 'Reintentar' para volver a descargar
2. Asegúrate de tener una conexión a internet estable
3. Si el problema persiste, elimina el modpack y vuelve a intentarlo

---

## Archivo en uso

**Error patterns:** `os error 32`, `being used by another process`, `utilizado por otro proceso`

**Solución:**

Un archivo está siendo utilizado por otro proceso.

1. Cierra Minecraft si está abierto
2. Cierra las ventanas del explorador de archivos que muestren la carpeta del modpack
3. Espera unos segundos y vuelve a intentarlo
4. Si persiste, reinicia el PC

---

## Error de conexión

**Error patterns:** `error decoding response`, `failed to read chunk`

**Solución:**

Hubo un error de red durante la descarga.

1. Haz clic en 'Reintentar' para intentarlo de nuevo
2. Comprueba tu conexión a internet
3. Si usas Wi-Fi, prueba a acercarte al router
4. Si el problema persiste, inténtalo más tarde

---

## No se puede conectar con Mojang

**Error patterns:** `piston-meta.mojang.com`, `error sending request.*mojang`, `launchermeta.mojang.com`

**Solución:**

No se pudo conectar con los servidores de Mojang.

1. Revisa tu conexión a internet
2. Si usas VPN, prueba a desactivarla
3. Comprueba que el antivirus no esté bloqueando el launcher
4. Inténtalo en unos minutos (los servidores podrían estar caídos)

---

## Antivirus bloqueando archivos

**Error patterns:** `NoClassDefFoundError.*GsonBuilder`, `com/google/gson/GsonBuilder`

**Solución:**

Tu antivirus puede estar bloqueando o eliminando archivos necesarios.

1. Añade una exclusión para %APPDATA%\LKLauncher en tu antivirus
2. Borra la carpeta %APPDATA%\LKLauncher\meta\libraries
3. Reinstala el modpack

Esto forzará la re-descarga de todas las librerías necesarias.

---

## Instalación de Forge fallida

**Error patterns:** `FileNotFoundException.*forge-installer-extracts`, `forge-installer.*not found`

**Solución:**

Los archivos de instalación de Forge están corruptos o faltan.

1. Añade una exclusión para %APPDATA%\LKLauncher en tu antivirus
2. Desinstala este launcher completamente
3. Borra la carpeta %APPDATA%\LKLauncher
4. Reinstala el launcher e inténtalo de nuevo

---

## Error de Java

**Error patterns:** `java virtual machine launcher`, `a java exception has occurred`

**Solución:**

Ocurrió un error de Java, normalmente por memoria insuficiente o interferencia del antivirus.

1. Cierra programas que consuman mucha memoria
2. Comprueba que el antivirus no esté bloqueando Java
3. Prueba a reducir la asignación de RAM en Ajustes
4. Si persiste, elimina el modpack y reinstálalo

---

## Verificación de descarga fallida

**Error patterns:** `sha256.*no coincide`, `sha256.*mismatch`, `descarga corrupta`, `download corrupt`

**Solución:**

El archivo descargado no coincide con el hash esperado.

1. Haz clic en 'Reintentar' para volver a descargar
2. Asegúrate de tener una conexión a internet estable
3. Si el problema persiste, tu conexión puede ser inestable

---

## Memoria insuficiente

**Error patterns:** `^crash_cause:out_of_memory$`

**Solución:**

Minecraft se ha quedado sin RAM.

1. Cierra el navegador y otros programas pesados
2. En las opciones del modpack, sube la RAM (o usa el valor recomendado)
3. Si tu PC tiene 8 GB o menos, da a Minecraft 4-5 GB, no más

---

## Versión de Java incorrecta

**Error patterns:** `^crash_cause:wrong_java$`

**Solución:**

Un mod necesita un Java más nuevo que el que se está usando.

1. En las opciones del modpack, quita la ruta de Java personalizada para que el launcher use el suyo
2. Pulsa Reparar y vuelve a intentarlo

---

## Mods duplicados

**Error patterns:** `^crash_cause:duplicate_mods$`

**Solución:**

Hay un mod instalado dos veces (normalmente una copia añadida a mano).

1. Abre la carpeta de la instancia → mods
2. Borra la copia que añadiste, o pulsa Reparar

---

## Falta un mod

**Error patterns:** `^crash_cause:missing_dependency$`

**Solución:**

Un mod necesita otro mod (o otra versión de Forge) que no está instalado.

1. Pulsa Reparar para volver a comprobar los archivos del modpack
2. Si añadiste mods a mano, quítalos
3. Si se repite, avisa en Discord: puede que el modpack necesite una actualización

---

## Conflicto entre mods

**Error patterns:** `^crash_cause:mod_conflict$`

**Solución:**

Dos mods no son compatibles entre sí.

1. Si añadiste mods a mano, quítalos y vuelve a intentarlo
2. Si no, pulsa Reparar
3. Si se repite, avísanos en Discord con el crash report

---

## Problema con el driver gráfico

**Error patterns:** `^crash_cause:graphics_driver$`

**Solución:**

El driver de tu tarjeta gráfica no pudo arrancar Minecraft.

1. Actualiza el driver gráfico (web de NVIDIA, AMD o Intel)
2. En portátiles, haz que el launcher use la gráfica dedicada
3. Reinicia el PC y vuelve a intentarlo

---

## Archivo de mod dañado

**Error patterns:** `^crash_cause:corrupt_file$`

**Solución:**

Un archivo de mod está dañado (una descarga cortada o el antivirus).

1. Pulsa Reparar
2. Si el antivirus puso archivos en cuarentena, restáuralos y añade una excepción para la carpeta del launcher

---

## Espacio en disco insuficiente

**Error patterns:** `^preflight:disk_space$`

**Solución:**

No hay espacio libre suficiente para instalar el modpack ({{detail}}).

1. Libera espacio (carpeta Descargas, Papelera, juegos antiguos)
2. O mueve la carpeta del launcher a otro disco en Ajustes → Carpeta del launcher

---

## Java ha sido eliminado

**Error patterns:** `^preflight:java_damaged$`

**Solución:**

El Java que descargó el launcher está incompleto: probablemente el antivirus lo puso en cuarentena.

1. Restaura java.exe desde la cuarentena del antivirus, o añade una excepción para la carpeta del launcher
2. Después pulsa Reintentar: el launcher descargará lo que falte

---

## Conexión segura rechazada

**Error patterns:** `TLS_CERTIFICATE_ERROR`, `^preflight:network_certificate$`

**Solución:**

No se ha aceptado el certificado de seguridad de un servidor de descarga, así que no se ha descargado nada.

1. Comprueba que la fecha y la hora del equipo son correctas
2. Desactiva el análisis HTTPS del antivirus o prueba otra red
3. Haz clic en Reintentar

---

## No se encuentra el servidor

**Error patterns:** `^preflight:network_dns$`

**Solución:**

El launcher no ha podido localizar la dirección de: {{detail}}.

1. Revisa tu conexión a internet
2. Si usas una VPN, un proxy o un DNS propio, prueba sin él
3. Haz clic en Reintentar

---

## Conexión rechazada

**Error patterns:** `^preflight:network_refused$`

**Solución:**

Se ha rechazado la conexión con {{detail}}.

1. Si usas un proxy, comprueba que está funcionando
2. Revisa el firewall o el antivirus
3. Haz clic en Reintentar

---

## El servidor no responde

**Error patterns:** `^preflight:network_timeout$`

**Solución:**

{{detail}} no ha respondido a tiempo.

1. Revisa tu conexión a internet
2. Espera unos minutos: puede que el servidor esté saturado
3. Haz clic en Reintentar

---

## No se pudo conectar

**Error patterns:** `^preflight:network_blocked$`

**Solución:**

El launcher no ha podido conectarse a: {{detail}}.

1. Revisa tu conexión a internet
2. Revisa el proxy, el firewall o el antivirus, o prueba otra red
3. Haz clic en Reintentar

---

## Cómo obtener logs

### Logs de Minecraft
Ubicación: `%APPDATA%\LKLauncher\instances\<id-del-modpack>\logs\latest.log`

Desde el launcher: en "Mis Modpacks", haz click en el botón de carpeta (Abrir Instancia) que aparece al lado del icono de configuración. Se abrirá el explorador de archivos en la carpeta del modpack. Dentro, entra a la carpeta `logs` y abre `latest.log`.
