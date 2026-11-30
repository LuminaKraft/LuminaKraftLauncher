# Mejora 5: que solo se entre con los mods del modpack (sin mod ni plugin en el servidor)

**Condiciones:** servidores Forge 1.20.1, premium y no premium, sin instalar ningún mod ni plugin extra en el servidor.

## Lo que hay que saber primero

1. **Sin código en el servidor, el servidor no puede ver los mods del cliente que no usan la red** (minimapas, X-ray, freecam, macros…). Minecraft no se los cuenta. Es una limitación del juego, no del launcher.
2. **Todo lo que se compruebe en el PC del jugador se puede falsear.** El launcher puede comprobar los mods, pero quien modifique el launcher puede mentir. Por eso esto sirve contra errores y contra tramposos poco dedicados, no contra uno decidido.
3. ⚠️ **Servidor no premium sin plugin de login:** con `online-mode=false`, cualquiera puede entrar con el nombre de otro jugador (incluido un admin). Eso es más grave que los mods y no se arregla desde el launcher.

## Opción A: lo que Forge ya hace solo (recomendada, coste 0)

Forge 1.20.1 compara los mods al conectar. **Rechaza al jugador** si:
- le falta un mod que el servidor tiene y que usa la red (casi todos los de contenido: bloques, mobs, objetos, máquinas…);
- tiene ese mod en una versión de red distinta;
- tiene un mod con red que el servidor no tiene.

**Qué hacer:**
- Instalar en el servidor **todos** los mods de contenido del modpack.
- Probarlo: quitar un mod de contenido en el cliente y comprobar que el servidor rechaza la entrada.

**Qué no cubre:** mods solo de cliente añadidos por el jugador (X-ray, minimapas…). Para eso, en el modpack del servidor el launcher ya bloquea los mods añadidos a mano (`allow_custom_mods=false` + integridad).

## Opción B: lista blanca que abre el launcher (sin mod ni plugin, con un servicio)

Usa dos funciones que trae Minecraft de serie: la **whitelist** y **RCON** (control remoto del servidor por contraseña).

1. El servidor tiene `white-list=true` y `enforce-whitelist=true`: nadie entra si no está en la lista.
2. Al pulsar Jugar, el launcher comprueba los mods (ya lo hace) y envía al servidor de LuminaKraft (una edge function de Supabase) el nombre del jugador y la "huella" de sus mods.
3. La función compara la huella con la oficial del modpack. Si coincide, ejecuta por RCON `whitelist add <nombre>`.
4. Una tarea cada pocos minutos quita de la lista a quien ya no está conectado.

**Pros:** sin mod ni plugin. Quien no use el launcher (o tenga los mods cambiados y el launcher sin modificar) no entra.

**Contras:**
- Necesita trabajo de tu compañero: la edge function, la contraseña de RCON y una tarea programada.
- **No se puede abrir RCON a internet sin más:** quien la descubra controla el servidor. Hace falta un firewall que solo deje entrar al servicio, o un pequeño programa en la misma máquina del servidor (no es un mod ni un plugin).
- Se puede saltar modificando el launcher (punto 2 de arriba).
- En no premium, mientras dura la ventana de la whitelist, otro jugador podría usar ese nombre (punto 3).
- En el launcher sería un cambio pequeño: pedir el acceso antes de abrir el juego y mostrar un mensaje si se deniega.

## Opción C: la única comprobación real (descartada por las condiciones)

Un mod en el servidor y otro en el cliente que se envíen la lista de mods al conectar. Es lo único que el servidor puede comprobar por sí mismo, aunque un cliente modificado también podría mentir.

## Recomendación

1. **Ya:** opción A. Revisa que todos los mods de contenido estén en el servidor y pruébalo.
2. **Si el servidor es no premium:** resolver antes el login (punto 3). Es la mayor puerta abierta.
3. **Opción B** solo si tu compañero puede montarla de forma segura (RCON cerrado a internet). Dime si la quieres y preparo la parte del launcher y un prompt para él, como con la base de datos.
