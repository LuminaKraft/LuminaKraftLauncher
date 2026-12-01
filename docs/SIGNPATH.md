# Firma de código de Windows con SignPath Foundation

El instalador de Windows no está firmado, por eso SmartScreen muestra el aviso azul.
SignPath Foundation firma gratis proyectos open source (este repo es público, GPL-3.0).
El workflow `build-and-release.yml` ya tiene el job `sign-windows`, que **no hace nada
hasta que se cree la variable `SIGNPATH_ORGANIZATION_ID`**.

## Pasos (una sola vez, los hace el dueño del repo)

1. Solicitar el programa en https://signpath.org/apply (proyecto open source, GPL-3.0,
   repo público). La aprobación es manual y puede tardar días o semanas.
   Requisito: el README debe tener la sección "Code signing policy" (ya añadida).
2. Con la cuenta aprobada, en SignPath crear:
   - Proyecto con slug `luminakraft-launcher`.
   - Política de firma `release-signing` (origen verificado: GitHub, este repo).
   - Configuración de artefacto con slug `installer`:
     ```xml
     <artifact-configuration xmlns="http://signpath.io/artifact-configuration/v1">
       <zip-file>
         <pe-file-set>
           <include path="*-setup.exe" max-matches="1"/>
           <authenticode-sign/>
         </pe-file-set>
       </zip-file>
     </artifact-configuration>
     ```
   - Instalar la app "SignPath GitHub Trusted Build System" y vincularla al repo.
3. En GitHub (Settings → Secrets and variables → Actions):
   - Secret `SIGNPATH_API_TOKEN` (token de un usuario CI de SignPath).
   - Variable `SIGNPATH_ORGANIZATION_ID` (ID de la organización en SignPath).
4. Publicar una release. El job descarga el instalador del borrador, lo firma,
   regenera la firma del actualizador (`.sig`) y corrige `latest.json`.

## Notas

- Si cambian los slugs en SignPath, hay que cambiarlos en el workflow.
- Un certificado nuevo puede seguir mostrando SmartScreen un tiempo hasta ganar reputación.
- El `.exe` interno de la app no se firma, solo el instalador (suficiente para SmartScreen).
- El workflow no se ha podido probar sin cuenta SignPath: probar primero con una pre-release.
