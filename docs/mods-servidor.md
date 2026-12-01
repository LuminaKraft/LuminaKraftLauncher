# Mods del servidor: qué debe tener y qué no (mejora 5, opción A)

Revisión de solo lectura de los 133 `.jar` de la instancia `a0d057cc-…` (One Piece World 2, modpack 1.2.3, Forge **47.4.20**, Minecraft 1.20.1), hecha el 2026-11-29. No se ha modificado ningún archivo.

## Cómo se ha decidido el tipo

En cada `.jar` se ha mirado:
- `META-INF/mods.toml`: si declara `displayTest = "IGNORE_SERVER_VERSION"` / `"IGNORE_ALL_VERSION"`, si la dependencia de `minecraft`/`forge` es `side = "CLIENT"` y qué mods pide y en qué lado.
- Si registra cosas que el servidor sincroniza (bloques, objetos, mobs) y si abre un canal de red propio.

**Importante:** el `displayTest` solo cambia el icono rojo/verde de la lista de servidores. Lo que hace que Forge eche a alguien al entrar es:
1. que el servidor tenga bloques/objetos/mobs que el jugador no tiene (o al revés), o
2. que un mod con canal de red esté en un lado y no en el otro, o en otra versión de red.

Por eso un mod "de contenido" aquí = registra cosas o tiene red y tiene que estar en los dos lados.

## Resumen

| Tipo | Cuántos | ¿En el servidor? |
|---|---|---|
| Contenido | 50 | **Sí, obligatorio.** Mismo archivo exacto que el modpack |
| Librería necesaria | 11 | **Sí.** La pide un mod de contenido o de servidor |
| Servidor (lógica) | 4 | **Sí.** Solo hacen algo en el servidor |
| Opcional en servidor | 19 | Tú eliges. Recomendados: Quick Skin, Emotecraft, ModernFix, FerriteCore, Packet Fixer |
| Solo cliente | 46 | **No.** Algunos (Oculus, Embeddium…) rompen un servidor dedicado |
| Dudoso | 3 | No hacen falta. Si los pones, prueba que arranca |

## Cosas raras que conviene saber

- **Copia los archivos tal cual desde el modpack, no los descargues por el nombre.** Varios `.jar` tienen dentro una versión distinta a la del nombre: `MinePiece-V17.jar` (dice 14), `HakminePiece-ver12.jar` (10), `transpondersnails-2.0.4.jar` (2.0.3), `kleiders-…-7.4.2…` (7.4.0), `Item-Obliterator-…-2.3.1` (2.3.0), `sodiumdynamiclights-1.0.10` (1.0.9), `melody_…_1.0.3` (1.0.2). Usa la huella SHA256 de la tabla para comprobarlo.
- `minepiecearmors-6.0.0-forge-1.20.1 - Copy.jar`: el nombre acaba en "- Copy" y dentro dice versión 1.0.0. Funciona, pero comprueba que en el servidor está **ese mismo archivo** (y no otro "minepiecearmors" además: dos copias del mismo mod no arrancan).
- **Voice Chat es obligatorio** porque lo exige Transponder Snails. El servidor necesita abrir el puerto **UDP 24454** (además del de Minecraft) o el chat de voz no funcionará, aunque sí se pueda entrar.
- En **no premium**, sin Quick Skin en el servidor cada jugador solo verá su propia skin.

## Lo que el servidor DEBE tener (65)

**Contenido (50):** alexscaves, bbb, citadel, connectiblechains, corpse, corundumguardian, creativecore, curios, damage_number, decocraft, easy_npc, easy_npc_bundle, easy_npc_config_ui, extraquests, farmersdelight, fish_of_thieves, ftb-library, ftb-quests, ftb-teams, ftb-xmod-compat, geckolib, HakminePiece, immersive_melodies, item_obliterator, kleiders-custom-renderer, littleframes, lootr, MinePiece, minepiecearmors, mmorpgtitles, naturalist, passablefoliage, pehkui, playerrevive, playerrevive-minepiece-compat, quest-kill-task, questsadditions, realmrpg_skeletons, sdm_market, sdm_ui_lib, sdmcore, sdmeconomy, sdmshop, smallships, snowrealmagic, stardew_fishing, timecontrol, transpondersnails, voicechat, zipline.

**Librerías (11):** architectury, balm, cloth-config, collective, cupboard, extralib, kiwi, necronomicon, player-animation-lib, puzzleslib, smartbrainlib.

**Lógica de servidor (4):** combatlog, configurabledeath, connectivity, respawninganimals.

## Lo que el servidor NO debe tener (46)

AmbientEnvironment, AmbientSounds, BadOptimizations, bocchium, CameraOverhaul, certain_questing_additions, chloride, cleanview, CullLessLeaves, Default Key Setup, drippyloadingscreen, **embeddium**, fancymenu, fancytoasts, flerovium, fragmentum, fzzy_config, gbf, giacomos_hud_conf, gnetum, gpumemleakfix, ImmediatelyFast, ImmersiveUI, KeybindHider, konkrete, melody, minecraft-cursor, MouseTweaks, MyServerIsCompatible, obscure_tooltips, OctoLib, **oculus**, particle_core, particular, physics-mod, RPG-HUD, ruok, seriousplayeranimations, SimpleCustomEarlyLoading, sodiumdynamiclights, sodiumoptionsapi, sodiumoptionsmodcompat, sound-physics-remastered, watermedia, watermedia_youtube_plugin, betterfpsdist.

## Prueba de 5 minutos

No se puede hacer con el launcher, porque su comprobación de integridad no te deja jugar si falta un mod. Hazla con otro launcher (Prism, CurseForge o el oficial con Forge **47.4.20**) y una **copia** de la carpeta `mods` (no toques la instancia del launcher).

1. Crea un perfil Forge 1.20.1 / 47.4.20 y pega una copia de los 133 mods. Entra al servidor: debe dejarte.
2. Quita `zipline-forge-1.20.1-1.2.2.jar` y entra. **Debe echarte** con un mensaje de mods que faltan o no coinciden (aparece `zipline`).
3. Vuelve a ponerlo y quita `bbb-forge-2.0pre4.jar` (solo bloques, sin red). **Debe echarte** por bloques/objetos que faltan.
4. Vuelve a ponerlo y quita `xaerominimap-forge-1.20.1-26.1.0.jar` (solo cliente). **Debe dejarte entrar**: así sabes que no echa de más.
5. Si en el paso 2 o 3 te deja entrar, ese mod no está en el servidor: revisa la lista de arriba.

Para comparar los archivos del servidor con esta tabla, en la carpeta del servidor:

```powershell
Get-ChildItem mods\*.jar | ForEach-Object { "{0}  {1}" -f (Get-FileHash $_ -Algorithm SHA256).Hash.Substring(0,16).ToLower(), $_.Name }
```

## Tabla completa

| Tipo | Mod (id) | Versión | Archivo | Por qué | Huella SHA256 (16 primeros) |
|---|---|---|---|---|---|
| Contenido | alexscaves | 2.0.2 | `alexscaves-2.0.2.jar` | Bloques, mobs y biomas | `131e205ce3eed384` |
| Contenido | bbb | 2.0pre4 | `bbb-forge-2.0pre4.jar` | Bloques (Building But Better) | `9127d9013708f727` |
| Contenido | citadel | 2.6.3 | `citadel-2.6.3-1.20.1.jar` | Librería con red; la pide Alex's Caves | `56c7ab87348a5292` |
| Contenido | connectiblechains | 2.1.0 | `connectiblechains-forge-1.20.1-2.1.0.jar` | Entidad de cadena + red | `59f9575c06175258` |
| Contenido | corpse | 1.20.1-1.0.23 | `corpse-forge-1.20.1-1.0.23.jar` | Entidad de cadáver + red | `8d77c5fc8dc981c7` |
| Contenido | corundumguardian | 2.2.0 | `corundumguardian-2.2.0-forge-1.20.1.jar` | Jefe (mob) y objetos | `a344e87bea1cd96f` |
| Contenido | creativecore | 2.12.38 | `CreativeCore_FORGE_v2.12.38_mc1.20.1.jar` | Con red; la piden LittleFrames y PlayerRevive | `629afffc34377f27` |
| Contenido | curios | 5.14.1+1.20.1 | `curios-forge-5.14.1+1.20.1.jar` | Ranuras de equipo + red | `1e817919a35b37cf` |
| Contenido | damage_number | 2.0.4 | `1.20.1-damage_number-2.0.4-all.jar` | El servidor envía los números de daño | `22a3bdb09836568d` |
| Contenido | decocraft | 3.0.4-1.20.1 | `decocraft-3.0.4-1.20.1-slim.jar` | ~4.000 bloques decorativos | `2a2554293dea4ea4` |
| Contenido | easy_npc | 6.20.0 | `easy_npc-forge-1.20.1-6.20.0.jar` | NPCs (entidades) + red | `61150b3917d5cdfb` |
| Contenido | easy_npc_bundle | 6.20.0 | `easy_npc_bundle-forge-1.20.1-6.20.0.jar` | Parte de Easy NPC | `3846f3d8b707acfa` |
| Contenido | easy_npc_config_ui | 6.20.0 | `easy_npc_config_ui-forge-1.20.1-6.20.0.jar` | Parte de Easy NPC, con red | `7016e6d7c1d7d6ba` |
| Contenido | extraquests | 1.7.0 | `ExtraQuests-1.7.0-1.20.1-Forge.jar` | Más tipos de misión | `088bdb55a2858492` |
| Contenido | farmersdelight | 1.20.1-1.3.2 | `FarmersDelight-1.20.1-1.3.2.jar` | Bloques, comida, cocina | `47aed94bb9192c49` |
| Contenido | fishofthieves | 3.2.3 | `fish_of_thieves-mc1.20.1-v3.2.3-forge.jar` | Peces nuevos (mobs y objetos) | `edf1f8e48c67dc4a` |
| Contenido | ftblibrary | 2001.2.13 | `ftb-library-forge-2001.2.13.jar` | Base de FTB Quests, con red | `41810281b6533626` |
| Contenido | ftbquests | 2001.4.22 | `ftb-quests-forge-2001.4.22.jar` | Misiones; el servidor guarda el progreso | `9ea9d159a78a2724` |
| Contenido | ftbteams | 2001.3.2 | `ftb-teams-forge-2001.3.2.jar` | Equipos; lo pide FTB Quests | `b1cb4d82ea9f137a` |
| Contenido | ftbxmodcompat | 2.1.3 | `ftb-xmod-compat-forge-2.1.3.jar` | Unión de FTB con otros mods | `16a8eb9de88d5c33` |
| Contenido | geckolib | 4.8.3 | `geckolib-forge-1.20.1-4.8.3.jar` | Animaciones; la piden MinePiece y Naturalist | `8b90e11871a58b63` |
| Contenido | hakminepiece | 10 | `HakminePiece-ver12.jar` | Objetos y mobs de One Piece | `84275a5f71321504` |
| Contenido | immersive_melodies | 0.6.1+1.20.1 | `immersive_melodies-0.6.1+1.20.1-forge.jar` | Instrumentos (objetos) + red | `3eaffc8239a87500` |
| Contenido | item_obliterator | 2.3.0 | `Item-Obliterator-NeoForge-MC1.20.1-2.3.1.jar` | Quita objetos; debe coincidir en los dos lados | `a0de109d3405fbf4` |
| Contenido | kleiders_custom_renderer | 7.4.0 | `kleiders-custom-renderer-7.4.2-forge-1.20.1-optimized.jar` | Con red; lo exige MinePiece | `1d8e5867c0096060` |
| Contenido | littleframes | 1.4.3 | `LittleFrames_FORGE_v1.4.3_mc1.20.1.jar` | Bloques de marcos/imágenes | `189b8745fbcc54ed` |
| Contenido | lootr | 0.7.35.94 | `lootr-forge-1.20-0.7.35.94.jar` | Cofres de botín por jugador | `01200ee5889e6bcc` |
| Contenido | minepiece | 14 | `MinePiece-V17.jar` | Mod principal: frutas, mobs, objetos | `fe1a82e8c9932618` |
| Contenido | minepiecearmors | 1.0.0 | `minepiecearmors-6.0.0-forge-1.20.1 - Copy.jar` | Armaduras de One Piece | `feea6ffb2bade083` |
| Contenido | mmorpgtitles | 2.3.2 | `mmorpgtitles-2.3.2-fixed-final.jar` | Títulos de jugador, con red | `cc3b12df748d7d4f` |
| Contenido | naturalist | 5.0pre2 | `naturalist-5.0pre2+forge-1.20.1.jar` | Animales nuevos | `2bdf7df54d5d0287` |
| Contenido | passablefoliage | 8.2.1 | `PassableFoliage-1.20.1-forge-8.2.1.jar` | Cambia la colisión de las hojas: si solo lo tiene uno, el jugador "tiembla" | `15c215f1782c21f1` |
| Contenido | pehkui | 3.8.2+1.20.1-forge | `Pehkui-3.8.2+1.20.1-forge.jar` | Cambia el tamaño de entidades, con red | `54210f454c166f65` |
| Contenido | playerrevive | 2.0.31 | `PlayerRevive_FORGE_v2.0.31_mc1.20.1.jar` | Reanimar jugadores, con red | `beeb560232c8ee69` |
| Contenido | playerreviveminepiececompat | 1.0.0 | `PlayerRevive-MinePiece-Compat-1.0.0-forge-1.20.1.jar` | Unión PlayerRevive + MinePiece | `92873d45c6fdd32e` |
| Contenido | questkilltask | 0.2.0+1.20.1-forge | `Quest Kill Task-0.2.0+1.20.1-forge.jar` | Misiones de matar mobs | `a8e38b9655e9ae44` |
| Contenido | questsadditions | 1.4.7 | `questsadditions-1.4.7.jar` | Extras de misiones, con red | `c0914e53b3545972` |
| Contenido | realmrpg_skeletons | 1.1.0 | `realmrpg_skeletons-1.1.0-forge-1.20.1.jar` | Esqueletos y objetos | `5206c8117f3869f6` |
| Contenido | sdm_market | 6.4.2 | `SDMMarket-forge-6.4.2.jar` | Mercado, con red | `472e9cd69570a507` |
| Contenido | sdm_ui_lib | 1.20.1-1.8.3 | `sdm_ui_lib-forge-1.20.1-1.8.3.jar` | La pide SDM Shop en los dos lados | `77c46330599f61ab` |
| Contenido | sdmcore | 2001.4.0 | `sdmcore-forge-2001.4.0.jar` | Base de los mods SDM | `cd6fe7ffe4f1a027` |
| Contenido | sdmeconomy | 2.2.0 | `SDMEconomy-1.20.1-forge-2.2.0.jar` | Economía, con red | `9c3a1320fa6dcc86` |
| Contenido | sdmshop | 1.20.1-7.1.11 | `SDMShop-forge-1.20.1-7.1.111.jar` | Tienda, con red | `2f65b0e577f0b0ae` |
| Contenido | smallships | 2.0.0-b1.4 | `smallships-forge-1.20.1-2.0.0-b1.4.jar` | Barcos (entidades) | `f79a4dcab3e1c8e4` |
| Contenido | snowrealmagic | 10.7.0 | `SnowRealMagic-1.20.1-Forge-10.7.0.jar` | Bloques de nieve | `969b0e396dc1d5f2` |
| Contenido | stardew_fishing | 3.7 | `stardew_fishing-3.7-1.20.1.jar` | Minijuego de pesca, con red | `42b26d951d6abbf8` |
| Contenido | timecontrol | 1.6.0 | `timecontrol-1.20.1-1.6.0.jar` | El servidor controla el día/noche y se lo envía al jugador | `69032c827e097351` |
| Contenido | transpondersnails | 1.20.1-2.0.3 | `transpondersnails-2.0.4.jar` | Den Den Mushi (objetos, mobs); exige Voice Chat | `dc8fcdeac3bd4af7` |
| Contenido | voicechat | 1.20.1-2.6.18 | `voicechat-forge-1.20.1-2.6.18.jar` | Chat de voz; lo exige Transponder Snails. Abrir puerto UDP 24454 | `bd677c153b140263` |
| Contenido | zipline | 1.2.2 | `zipline-forge-1.20.1-1.2.2.jar` | Tirolina, con red | `c91250d82b235383` |
| Librería necesaria | architectury | 9.2.14 | `architectury-9.2.14-forge.jar` | La piden FTB, SDM, Quick Skin… | `218b471d0b8a1f6c` |
| Librería necesaria | balm | 7.3.38 | `balm-forge-1.20.1-7.3.38-all.jar` | Librería con red | `cbe8008218f0f574` |
| Librería necesaria | cloth_config | 11.1.136 | `cloth-config-11.1.136-forge.jar` | La pide Fish of Thieves | `1e895e85cf5b1e19` |
| Librería necesaria | collective | 8.25 | `collective-1.20.1-8.25.jar` | Librería con red | `250faee787661a5a` |
| Librería necesaria | cupboard | 1.20.1-3.7 | `cupboard-1.20.1-3.7.jar` | La pide Connectivity | `7c6069d42e3693dc` |
| Librería necesaria | extralib | 3.0.6 | `ExtraLib-3.0.6-1.20.1-Forge.jar` | La pide Extra Quests | `7df333b8977cdb03` |
| Librería necesaria | kiwi | 11.10.2+forge | `Kiwi-1.20.1-Forge-11.10.2.jar` | La piden Snow! Real Magic y Passable Foliage | `cbe7664e7502c199` |
| Librería necesaria | necronomicon | 1.6.0 | `Necronomicon-Forge-1.6.0+1.20.1.jar` | La pide Item Obliterator | `403b23457288c624` |
| Librería necesaria | playeranimator | 1.0.2-rc1+1.20 | `player-animation-lib-forge-1.0.2-rc1+1.20.jar` | La pide MinePiece | `90d9965cb9efdbda` |
| Librería necesaria | puzzleslib | 8.1.33 | `PuzzlesLib-v8.1.33-1.20.1-Forge.jar` | La pide Respawning Animals | `f3077a9f817629b8` |
| Librería necesaria | smartbrainlib | 1.15 | `SmartBrainLib-forge-1.20.1-1.15.jar` | IA de mobs; no estorba en servidor | `665f65f77cc36379` |
| Servidor (lógica) | combatlog | 2.6 | `combatlog-forge-2.6+1.20.1.jar` | Castiga salir en combate: solo actúa en el servidor | `60ea9d233d69477a` |
| Servidor (lógica) | configurabledeath | 1.20.1-1.0.3 | `configurabledeath-1.20.1-1.0.3.jar` | Reglas al morir: solo actúa en el servidor | `beac4304669d7a44` |
| Servidor (lógica) | connectivity | 1.20.1-7.6 | `connectivity-1.20.1-7.6.jar` | Arregla desconexiones del servidor | `fbfa83da5a6f5717` |
| Servidor (lógica) | respawninganimals | 8.2.1 | `RespawningAnimals-v8.2.1-1.20.1-Forge.jar` | Reaparición de animales: solo actúa en el servidor | `411b918a7e68f377` |
| Opcional en servidor | alltheleaks | 1.1.1+1.20.1-forge | `alltheleaks-1.1.1+1.20.1-forge.jar` | Arregla fugas de memoria | `7b8e945da294b745` |
| Opcional en servidor | cerulean | 1.0.0 | `cerulean-forge-1.0.0-1.20.1.jar` | Optimiza logros; donde más ayuda es en el servidor | `bb32352699823db6` |
| Opcional en servidor | distanthorizons | 3.0.3-b | `DistantHorizons-3.0.3-b-1.20.1-fabric-forge.jar` | En servidor genera el paisaje lejano; gasta CPU y disco | `591c07d649dde766` |
| Opcional en servidor | emotecraft | 2.2.7-b.build.50 | `emotecraft-for-MC1.20.1-2.2.7-b.build.50-forge.jar` | Sin él en el servidor, los demás no ven tus emotes | `ffaac96e37e6fa95` |
| Opcional en servidor | ferritecore | 6.0.1 | `ferritecore-6.0.1-forge.jar` | Ahorra memoria en los dos lados | `9c2c9396a49e796d` |
| Opcional en servidor | ftbqoptimizer | 2.1.0-1.20.1 | `FTBQuestsOptimizer-forge-2.1.0-1.20.1.jar` | Optimiza FTB Quests | `5b2343d9b2c94f02` |
| Opcional en servidor | ftbquestsfreezefix | 1.0.0 | `ftbquestsfreezefix-forge-1.0.0-1.20.1.jar` | Arreglo de FTB Quests | `55042027ecfc50c6` |
| Opcional en servidor | mcreator_mem_fix | 1.0.4 | `MCreatorMemFix-1.0.4.jar` | Memoria de mods MCreator (MinePiece) | `3eb2bab5ac5a8b45` |
| Opcional en servidor | modernfix | 5.27.50+mc1.20.1 | `modernfix-forge-5.27.50+mc1.20.1.jar` | Rendimiento en los dos lados | `2547ce60f9e8d140` |
| Opcional en servidor | notenoughcrashes | 4.4.9+1.20.1 | `notenoughcrashes-4.4.9+1.20.1-forge.jar` | Mejores informes de crash | `e944656f2671b87d` |
| Opcional en servidor | packetfixer | 3.3.2 | `packetfixer-3.3.2-1.18-1.20.4-merged.jar` | Sube el límite de paquetes; recomendado en los dos lados con tantos mods | `12f96ecb8e61e0b3` |
| Opcional en servidor | pickupnotifier | 8.0.0 | `PickUpNotifier-v8.0.0-1.20.1-Forge.jar` | IGNORE_ALL_VERSION: funciona solo en cliente | `b343d2068413d895` |
| Opcional en servidor | quickskin | 2.6.2.4 | `Quick Skin - Forge - 1.20.1-2.6.2.4.jar` | Recomendado: sin él en el servidor no se comparten las skins (clave en no premium) | `59508bb8d87a8bc8` |
| Opcional en servidor | radium | 0.12.4+git.26c9d8e | `radium-mc1.20.1-0.12.4+git.26c9d8e.jar` | Rendimiento de la lógica | `b42584e2672d6b53` |
| Opcional en servidor | saturn | 0.1.3 | `saturn-mc1.20.1-0.1.3.jar` | Ahorra memoria | `7e6dcc7c2b0db19e` |
| Opcional en servidor | starlight | 1.1.2+forge.1cda73c | `starlight-1.1.2+forge.1cda73c.jar` | Luz más rápida | `e90763c86d362c7c` |
| Opcional en servidor | txnilib | 1.0.24 | `txnilib-forge-1.0.24-1.20.1.jar` | Solo la pide Cerulean | `71ca69345ef76390` |
| Opcional en servidor | xaerominimap | 26.1.0 | `xaerominimap-forge-1.20.1-26.1.0.jar` | Funciona sin servidor | `529257c33bf3caca` |
| Opcional en servidor | xaeroworldmap | 1.41.0 | `xaeroworldmap-forge-1.20.1-1.41.0.jar` | Funciona sin servidor | `7c9d5f29054f8df7` |
| Solo cliente | ambientenvironment | 11.0.0.1 | `AmbientEnvironment-forge-1.20.1-11.0.0.1.jar` | Ambiente visual | `4889e05ade9095a4` |
| Solo cliente | ambientsounds | 6.3.8 | `AmbientSounds_FORGE_v6.3.8_mc1.20.1.jar` | Sonidos ambiente | `41688a2ba90e5b07` |
| Solo cliente | badoptimizations | 2.4.1 | `BadOptimizations-2.4.1-1.20.1.jar` | Declara minecraft solo en CLIENT | `3da53cdf856757d9` |
| Solo cliente | betterfpsdist | 1.20.1-6.0 | `betterfpsdist-1.20.1-6.0.jar` | Distancia de dibujo | `0fa8855bcdc67962` |
| Solo cliente | bocchium | 1.20.1-0.0.3 | `bocchium-1.20.1-0.0.3.jar` | Dibujo | `8cd971cc5774aed3` |
| Solo cliente | cameraoverhaul | 2.1.1-forge+mc.1.20-1.20.5 | `CameraOverhaul-v2.1.1-forge+mc[1.20-1.20.5].jar` | Movimiento de cámara | `af4f381a19c7ce39` |
| Solo cliente | certain_questing_additions | 1.1.7 | `certain_questing_additions-forge-1.1.7+mc1.20.1.jar` | Mejoras visuales de FTB Quests; declara clientSideOnly | `2c767c5441672123` |
| Solo cliente | chloride | 1.7.7 | `chloride-FORGE-mc1.20.1-v1.7.7.jar` | IGNORE_SERVER_VERSION y lado CLIENT | `e843d67cf01e93ce` |
| Solo cliente | cleanview | 1.20.1-v1 | `cleanview-1.20.1-v1.jar` | Partículas de pociones; IGNORE_ALL_VERSION | `20ae09339ee2cae7` |
| Solo cliente | culllessleaves | 1.20.1-1.0.5 | `CullLessLeaves-Reforged-1.20.1-1.0.5.jar` | Dibujo de hojas | `b91ca5cd028b1c91` |
| Solo cliente | default_key_setup | 1.0.0.6 | `[MC-1.20.X] Default Key Setup v1.0.0.6 - 2024-4-1.jar` | Lado CLIENT | `b9f1e0f5b6952f1a` |
| Solo cliente | drippyloadingscreen | 3.1.2 | `drippyloadingscreen_forge_3.1.2_MC_1.20.1.jar` | Pantalla de carga; lado CLIENT | `fd548c4b9fd87f93` |
| Solo cliente | embeddium | 0.3.31+mc1.20.1 | `embeddium-0.3.31+mc1.20.1.jar` | Motor de dibujo | `eed3d1325f2acc2f` |
| Solo cliente | fancymenu | 3.9.3 | `fancymenu_forge_3.9.3_MC_1.20.1.jar` | Menús personalizados | `048a0cd7c15d8e4a` |
| Solo cliente | fancytoasts | 1.4.7 | `fancytoasts-forge-1.20.1-1.4.7.jar` | Notificaciones; lado CLIENT | `69ffead0faeba049` |
| Solo cliente | flerovium | 1.2.18 | `flerovium-forge-1.20.1-1.2.18-all.jar` | Lado CLIENT | `12b79b6f4e8129dd` |
| Solo cliente | fragmentum | 1.3.0 | `fragmentum-forge-1.20.1-1.3.0.jar` | Solo la pide Obscure Tooltips | `be2e501ddc44ec9e` |
| Solo cliente | fzzy_config | 0.7.6+1.20.1+forge | `fzzy_config-0.7.6+1.20.1+forge.jar` | Solo la pide Particle Core | `d39cd5d6b23b8646` |
| Solo cliente | gbf | 1.0.1 | `gbf-1.0.1.jar` | Arreglo de dibujo de GeckoLib | `f3bec0b361bb99d5` |
| Solo cliente | giacomos_hud_conf | 1.0.2 | `giacomos_hud_conf-1.20.1-1.0.2.jar` | HUD; IGNORE_ALL_VERSION | `8a2c7b39311ea54b` |
| Solo cliente | gnetum | 2.4.5 | `gnetum-2.4.5.jar` | Dibujo | `1e2b500c20619f36` |
| Solo cliente | gpumemleakfix | 1.20.1-1.8 | `gpumemleakfix-1.20.1-1.8.jar` | Memoria de la tarjeta gráfica | `a7019442f1b07b1a` |
| Solo cliente | immediatelyfast | 1.5.4+1.20.4 | `ImmediatelyFast-Forge-1.5.4+1.20.4.jar` | IGNORE_ALL_VERSION y lado CLIENT | `da781a31b2c8d8a8` |
| Solo cliente | immersiveui | 0.3.0 | `ImmersiveUI-FORGE-0.3.0.jar` | Animaciones de menús | `7295ae6681b178ed` |
| Solo cliente | keybindhider | 1.3 | `KeybindHider-Forge-1.20.1-1.3.jar` | Teclas | `d2a4b7712b548874` |
| Solo cliente | konkrete | 1.8.0 | `konkrete_forge_1.8.0_MC_1.20-1.20.1.jar` | Librería de FancyMenu | `e78686b92c3761ec` |
| Solo cliente | melody | 1.0.2 | `melody_forge_1.0.3_MC_1.20.1-1.20.4.jar` | Librería de FancyMenu | `933e2a7e79c4594f` |
| Solo cliente | minecraft_cursor | 3.11.3+1.20.1 | `minecraft-cursor-forge-3.11.3+1.20.1.jar` | IGNORE_ALL_VERSION y lado CLIENT | `d2f42629e1cd2e36` |
| Solo cliente | mousetweaks | 2.25.1 | `MouseTweaks-forge-mc1.20.1-2.25.1.jar` | Ratón en el inventario | `6c27d16aa715ac66` |
| Solo cliente | myserveriscompatible | 1.0 | `MyServerIsCompatible-1.20-1.0.jar` | Solo cambia el icono de la lista de servidores | `74bd64fe43eefa4a` |
| Solo cliente | obscure_tooltips | 3.10.0 | `obscure_tooltips-forge-1.20.1-3.10.0.jar` | Tooltips | `10a5dffbcf728f92` |
| Solo cliente | octolib | 0.5.0.1 | `OctoLib-FORGE-0.5.0.1+1.20.1.jar` | Solo la pide Immersive UI | `5bb146c691f2c505` |
| Solo cliente | oculus | 1.8.0 | `oculus-mc1.20.1-1.8.0.jar` | Shaders (rompe un servidor dedicado) | `0945df0cba0f62b3` |
| Solo cliente | particle_core | 0.3.3+1.20.1+forge | `particle_core-0.3.3+1.20.1+forge.jar` | Lado CLIENT | `bd4023e4618333f3` |
| Solo cliente | particular | 1.2.7 | `particular-1.20.1-Forge-1.2.7.jar` | Partículas decorativas | `6690973d8d9c651d` |
| Solo cliente | physicsmod | 3.0.17 | `physics-mod-pro-v171l-forge-1.20.1.jar` | Física visual; IGNORE_ALL_VERSION | `7042db4e61879fdd` |
| Solo cliente | rpghud | 3.10.3 | `[1.20.1][Forge] RPG-HUD-3.10.3.jar` | HUD | `9a1491701e3438ee` |
| Solo cliente | ruokmod | 1.7.2 | `ruok-forge_1.20.1-1.7.2.jar` | Optimización de cliente | `cc0592210c4b9fbb` |
| Solo cliente | seriousplayeranimations | 1.1.1 | `seriousplayeranimations-1.1.1.jar` | Animaciones del jugador | `e806a058a7bb260b` |
| Solo cliente | simplecustomearlyloading | 2.0.1 | `SimpleCustomEarlyLoading-2.0.1-forge.jar` | Pantalla de carga temprana (no es un mod normal) | `a17e66024988d1da` |
| Solo cliente | sodiumdynamiclights | 1.0.9 | `sodiumdynamiclights-forge-1.0.10-1.20.1.jar` | Luces dinámicas | `dff5325abb58c0c8` |
| Solo cliente | sodiumoptionsapi | 1.0.10 | `sodiumoptionsapi-forge-1.0.10-1.20.1.jar` | Opciones de Embeddium | `37ec0b6248f04e85` |
| Solo cliente | sodiumoptionsmodcompat | 1.0.0 | `sodiumoptionsmodcompat-forge-1.0.0-1.20.1.jar` | Opciones de Embeddium | `34e4c3ef79e882cc` |
| Solo cliente | sound_physics_remastered | 1.20.1-1.5.1 | `sound-physics-remastered-forge-1.20.1-1.5.1.jar` | IGNORE_ALL_VERSION | `591fa317c4e46203` |
| Solo cliente | watermedia | 2.1.37 | `watermedia-2.1.37.jar` | IGNORE_SERVER_VERSION; LittleFrames la pide solo en CLIENT | `cdd8e1b50e4dee08` |
| Solo cliente | watermedia_youtube_plugin | 2.1.2 | `watermedia_youtube_plugin-2.1.2.jar` | IGNORE_SERVER_VERSION | `95c2841103b4d1e0` |
| Dudoso | kotlinforforge | 4.12.0 | `kotlinforforge-4.12.0-all.jar` | Ahora solo lo usan mods de cliente. En servidor no estorba | `6a66c6a68ec09f87` |
| Dudoso | krypton_fnp | 0.2.28.2-1.20.1 | `Krypton FNP-forge-1.20.1-0.2.28.2-1.20.1.jar` | Optimiza la red; declara clientSideOnly pero toca el servidor. Si lo pones, pruébalo antes | `4a3ee9c1fceff4c4` |
| Dudoso | lexiconfig | 1.4.21-epic | `lexiconfig-forge-1.4.21-epic.jar` | Librería que no pide ningún mod. En servidor no estorba | `df5775bc100a7a01` |
