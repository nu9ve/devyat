# Contrato devyat → Clipper

La app se llamó **Stalker** hasta el 28 de diciembre de 2026. Desde la revisión 1.9 escribe su nombre nuevo, y las sesiones de antes no se tocan: un lector acepta los dos, `devyat` y `stalker`, en el sufijo de la carpeta, en `producer` y en los schemas (`…-events/1`, `…-highlights/1`, `…-library/1`). El resto del contrato es el mismo para las dos.

| | |
| --- | --- |
| Contrato | `devyat-clipper/1` (revisión 1.9; antes, `stalker-clipper/1`) |
| Productor | devyat ≥ 0.3.0 (`manifest.schemaVersion = 3`); `project` y nombres de media desde 0.4.0; adiciones 1.3 desde 0.5.0; 1.4 desde build 7; 1.5 desde build 10; 1.6 desde build 31; 1.7 desde build 39; 1.8, devyat para Windows |
| Contratos comunes | n-creator-utils `docs/contracts/` (naming v1, biblioteca v1): nombres de carpeta, archivo y liberación |
| Consumidor | Clipper, working tree sobre `a94ae65` (2026-10-29) |
| Estado | Productor y consumidor CLI/TUI verificados con fixtures; revisión explícita project-only publicada por nüün y adoptada por Clipper. devyat build 8 instalada; aceptación física pendiente: [estado](estado.md) |
| Detalle de eventos | [input-events.md](input-events.md) |

## Cómo usar este documento

- Es la única fuente de verdad del intercambio. La sesión de Clipper lo lee
  completo antes de diseñar.
- **Clipper sólo edita la sección [Notas de Clipper](#notas-de-clipper)** (al
  final): decisiones, dudas, cosas que necesita de devyat. El resto lo
  mantiene devyat.
- Un cambio incompatible sube la versión (`devyat-clipper/2`) y se anota en
  [Cambios](#cambios). Campos nuevos opcionales no cambian la versión: el
  importador debe ignorar campos desconocidos.
- Los nombres de comandos y modelos de Clipper que aparecen aquí son
  históricas cuando se indican como propuestas; las APIs de revisión vigentes se fijan abajo.

## 1. Qué es devyat

App de barra de menú para macOS que graba pantalla, el audio de la
computadora, el micrófono y (opcional) teclado/mouse. Cada grabación es una
carpeta lista para editar. Clipper es el editor: sincroniza con cámaras
externas, corta, compone y añade overlays.

Casos de uso que el importador debe cubrir:

| Caso | Video | Voz final | Para qué sirve el micrófono de devyat |
| --- | --- | --- | --- |
| **Screencast / Tutorial** | `screen.mov` | `mic.wav` | Es la voz |
| **Multicam** | Cámara(s) externa(s) + `screen.mov` | Audio de la cámara | Sólo para encontrar el offset con la cámara; fuera de la mezcla |
| **Sólo pantalla** | `screen.mov` | — (o el audio de la compu) | No hay micrófono |

En todos los casos el **audio de la computadora** (lo que sonaba: videos,
demos, apps) va en la mezcla final, nunca mezclado con el micrófono.

## 2. Carpeta de sesión

```text
devyat_2026-10-23_18-00-00.devyat/      # sin proyecto
26OCT23-180000_DEVYAT_12-31_MX-PROYECTO[].devyat/   # con proyecto (0.4), o renombrada por el archivador
  manifest.json
  screen.mov            # stream 0: video H.264/HEVC · stream 1 (a:0): audio de la compu PCM
  screen-2.mov          # opcional: pantallas adicionales, sin audio
  mic.wav               # opcional: voz derivada (mic.caf si pasa de ~4 GB)
  events.ndjson         # opcional: teclado, mouse, app activa
  scene.ndjson          # opcional (1.6): lo hecho en vivo; la cámara de multicam como se vio al grabar
  midi.ndjson           # opcional (1.6): el MIDI crudo compacto, si se tocó un controlador
  highlights.json       # opcional: derivado de events.ndjson
  sources/system.mov    # audio de la compu independiente (misma señal que screen.mov:a:0)
  sources/mic.mov       # micrófono original sin procesar: la entrada de la voz, o todas (1.5)
  sources/mic-2.mov     # opcional: segmento siguiente si cambió el dispositivo/formato
```

| Archivo | Rol sugerido en Clipper | Notas |
| --- | --- | --- |
| `screen.mov` | `SOURCE_ROLE_SCREEN` (video) + audio de la compu | VFR. El audio puede empezar después de 0 (`start_time`). Sin las ventanas de devyat, salvo una nota de voz con «Mostrar la nota en el video»: esos cuadros llevan la ola, el desenfoque y la burbuja (en `screen.mov` y `screen-N.mov`) |
| `screen-N.mov` | `SOURCE_ROLE_SCREEN` adicional | Mismo reloj que `screen.mov` |
| `mic.wav` | Tutorial: `SOURCE_ROLE_AUDIO_MASTER`. Multicam: referencia de sync, fuera de mezcla | Ya alineado y del largo de la sesión |
| `sources/system.mov` | Alternativa al audio de `screen.mov` si se quiere una fuente sólo-audio | **No** usar junto con `screen.mov:a:0` |
| `sources/mic*.mov` | Respaldo/autoridad; no importar por defecto | Crudo: la entrada elegida, o todas las de la interfaz (`tracks[].inputs`, 1.5) |
| `events.ndjson`, `highlights.json` | Señales para overlays/zooms, opt-in | §7 |
| `scene.ndjson` | Layout inicial de multicam (`pip_layout`), marcadores, escenas | Adiciones 1.6 y 1.7 |
| `midi.ndjson` | Ignorar por ahora | Adiciones 1.6 |

**El nombre de la carpeta no es identidad.** Puede ser `devyat_fecha`, el
nombre de media `YYMONDD-HHMMSS_DEVYAT_MM-SS_PAIS-PROYECTO[]` (con `-N[]`
si hubo colisión) o el que le dé n-creator-utils al archivar o mover la
sesión (`relayout`). Reconocer una sesión por el sufijo `.devyat` o `.stalker` y validarla
por su `manifest.json` (`producer` `devyat` o `stalker`, `schemaVersion`,
`sessionID`); nunca por el patrón `devyat_…`. `sessionID` se compara como
UUID: devyat lo escribe en mayúsculas y otras herramientas en minúsculas.
Una ruta cambiada con el mismo `sessionID` es la misma sesión (relink), no
una nueva.

Reglas de seguridad del importador: resolver rutas dentro de la carpeta;
rechazar traversal, rutas absolutas y links que salgan; aceptar sólo los
nombres de este contrato (patrones en `SessionLayout.isValid` de devyat);
no ejecutar nada de la metadata.

### Adiciones 1.3 · devyat 0.5.0

- `sources/system*.mov` y `sources/mic*.mov` admiten **ALAC sin pérdida de
  16 bits**, además de PCM. Es una optimización opt-in antes de `completed`:
  mismos nombres, canales, muestras y reloj. devyat compara SHA-256 del PCM
  decodificado completo y sus intervalos de muestras; sólo sustituye si ahorra
  espacio. Si no se admite el layout (p. ej. seis entradas discretas), conserva
  PCM con aviso. `tracks[].audioEncoding: "alac"` es opcional; **hacer probe**,
  no inferir codec del `.mov` ni de la ausencia del hint durante recuperación.
  El audio dentro de `screen.mov` y `mic.wav`/`mic.caf` siguen siendo PCM.
- `epochWallClock` opcional: RFC3339 con milisegundos (`…12:34:56.123Z`),
  hora civil muestreada junto al epoch de captura. `captureTimeZone` opcional:
  identificador IANA de la zona de captura. Son metadata para display/agrupación,
  no timestamps para sincronizar. Consumidores anteriores siguen con `createdAt`;
  los nuevos pueden usar `epochWallClock` como origen civil del t=0. No garantiza
  precisión absoluta de milisegundos del reloj del SO.
- Eventos `app`: `pid` opcional identifica el proceso activado en ese instante,
  incluso si dos procesos comparten bundle. No es id de ventana ni identidad
  persistente. No cambia `devyat-events/1` ni las agrupaciones de highlights.
- Liberación: `captures.archived` sólo informa archivo; devyat 0.5 delega el
  retiro a nüün con plan, dependencias y reenlace de Clipper. Ya no ejecuta
  `archived --trash`. Registro de biblioteca y naming v1 sin cambios.

### Adiciones 1.5 · devyat build 10

- `sources/mic*.mov` guarda **sólo la entrada de la voz** por defecto cuando
  `preset.voice.channel` elige una y la interfaz entrega más de una: mono, sin
  procesar, mismas muestras y reloj que esa entrada. `preset.backupAllInputs:
  true` (o no elegir entrada) conserva todas, como antes.
- Campos opcionales de la pista `microphone`: `inputs` (entradas del
  dispositivo que trae el archivo, base 0, en orden; `[0]` = entrada 1) y
  `deviceChannels` (cuántas entregaba el dispositivo). Ausentes = el archivo
  trae todas las entradas tal como llegaron. `channels` sigue siendo lo que
  hay en el archivo; **hacer probe** igual que antes.
- `mic.wav` no cambia: la misma entrada, ganancia y limitador. Con un respaldo
  mono, `voiceRendering.channel` sigue diciendo qué entrada del dispositivo es.

Compatibilidad comprobada con `inspect_session` de Clipper `3a156f5` sobre cinco
fixtures (ALAC/PCM, segmentos, voz y eventos). No implica adopción de PID/hora
civil por sí sola ni validación de render largo. Clipper documentó después su
adopción 1.3 en sus Notas, conservadas abajo. Cierre de metadata:
[retitle coordinado](https://github.com/nu9ve/n-creator-utils/blob/master/docs/contracts/stalker-retitle-v1.md).

### Adiciones 1.6 · devyat build 31

**`scene.ndjson`** (opcional): lo que se hizo en vivo durante la grabación, una línea JSON por acción, en orden de
`t`. Lo escribe la app (no el motor de captura) y existe sólo si hubo algo que anotar. No está en `outputs` del
manifest: se reconoce por su nombre, que el importador debe sumar a su lista de nombres aceptados, igual que
`midi.ndjson`. Las líneas de un tipo desconocido se ignoran.

Campos comunes: `t` (µs desde el epoch de la sesión, §3), `type`, `source` (`midi`, `keyboard`, `menu`, `panel`,
`overlay` o `recording`) y `control` opcional (el control del aparato).

| `type` | Campos | Qué es |
| --- | --- | --- |
| `pip_layout` | `track`, `pip_position`, `pip_aspect`, `pip_size`, `pip_radius`, `canvas`, `rect`, `visible` | Dónde estaba el recuadro de la cámara de multicam mientras se grababa (abajo) |
| `marker` | — | Un marcador puesto a mano |
| `scene` | `scene`, `transition` (`cut` o `fade`), `ms` | Cambio de escena en la ventana de escena de devyat |
| `pip` | `visible`, `corner` (`topLeft`…) | El PiP de la **ventana de escena** de devyat (lo que se compartió en una llamada), no el de multicam |
| `lights` | `look` con `transition` o `ms`, o `target` con `on` | Un cambio de luces |

**`pip_layout`, la cámara de multicam vista al grabar.** Mientras graba, devyat muestra sobre la pantalla un
recuadro donde Clipper pondrá la cámara en multicam, con la geometría de su PiP horizontal
(`hd_pip_size` y `legacy_pip_origin` de `multicam_manifest/geometry.rs`). El recuadro no sale en `screen.mov`. La
persona lo arrastra a otra esquina o le cambia proporción y tamaño, y cada cambio deja una línea.

- **La primera línea** (`source: "recording"`) es el estado al empezar y vale desde `t = 0`, aunque su `t` sea
  mayor (en grabaciones reales llega entre 0.2 y 4.1 s). Cada línea siguiente vale desde su `t` hasta la próxima.
- **Valores con los nombres de Clipper:** `pip_position` (`top_left`, `top_right`, `bottom_left`, `bottom_right`) es
  `multicam_legacy_pip_position` o `ProgramEditSegment.pip_position`; `pip_aspect` (`3:4`, `1:1`, `4:3`, `16:9`) es
  `multicam_pip_aspect`; `pip_size` (`s`, `m`, `l`, `xl`) es `multicam_pip_size`; `pip_radius` es `multicam_pip_radius`.
- **`canvas`** es el cuadro de la edición que supuso el recuadro: `source` (el tamaño de la pantalla, como
  `output_preset: auto`), `hd_1080p` o `hd_4_3`.
- **`rect`** es `[x, y, ancho, alto]` en fracciones de `screen.mov`, con origen arriba a la izquierda. Puede salir de
  0–1 si el cuadro de la edición tiene otra forma que la pantalla (cae sobre las bandas). Sirve para quien no use la
  geometría de Clipper; Clipper debe recalcular con sus enumerados.
- **`track`** es `screen`: el recuadro siempre es sobre la pantalla principal de la sesión. Con «Ventana» no hay recuadro.
- **`visible`** siempre es `true` en 1.6. Desde 1.7, `false` es «sin cámara en este tramo» (abajo).

**Uso sugerido en Clipper,** nada bloqueado: al armar un grupo multicam con la pantalla de una sesión de devyat,
el layout **inicial** sale de estas líneas. Con una sola línea, `multicam_legacy_pip_position`, `multicam_pip_aspect`
y `multicam_pip_size` del grupo. Con varias, rangos `pip` de `program_edit`, uno por línea, con sus `t` llevados al
reloj maestro con el offset del sync (§6). La persona los cambia después como cualquier otro rango, y el editor de
waveform los muestra como «grabado en devyat». neuf los recibe del motor de Clipper.

**`midi.ndjson`** (opcional): el MIDI crudo compacto de un controlador que se tocó al grabar (sólo los cambios, con el
`t` de la sesión). Clipper puede ignorarlo.

**`events.ndjson`:** desde la build 31, los clics, arrastres y scroll sobre ventanas de devyat (el recuadro,
Configuración, el menú) no se registran: no salen en el video, así que no deben animarse.

### Adiciones 1.7 · devyat build 39

El recuadro de la cámara puede ser también otro de los layouts de `program_edit` de Clipper, no sólo el PiP en una
esquina, y escribe una sola línea por gesto. `pip_layout` sigue siendo el mismo tipo de línea; todo lo nuevo es
opcional y un lector 1.6 sigue leyendo lo que ya leía.

| Cambio | Qué es |
| --- | --- |
| `layout` (nuevo) | El `layout` de `ProgramEditSegment` de Clipper. Ausente = `pip` (líneas 1.6) |
| `primary` (nuevo) | Sólo con `layout: "fullscreen"`: `screen` (sólo la pantalla) o `camera` (sólo la cámara) |
| `visible` | `false` = sin cámara en este tramo; hoy sólo con `fullscreen` + `primary: "screen"` |
| `rect` | Sólo cuando el tramo muestra pantalla y cámara; ausente con `fullscreen` |
| Una línea por gesto | Arrastre, cuadrícula de esquinas y menús escriben al asentarse (anti-rebote de 300 ms) |

**`layout`**, con los nombres de Clipper (`PROGRAM_LAYOUTS` de `rpc_writes/sync_writes.rs`). devyat sólo ofrece
los que Clipper dibuja en un cuadro horizontal; en uno vertical (una región o pantalla vertical con `canvas:
source`) sólo `pip` y `fullscreen`.

| `layout` | Qué necesita | Lo que dibuja Clipper (`multicam_manifest/geometry.rs`) |
| --- | --- | --- |
| `pip` | `pip_position`, `pip_aspect`, `pip_size`, `pip_radius` | La cámara en una esquina sobre la pantalla (como en 1.6) |
| `pip_center` | — | La cámara 16:9 grande al centro sobre la pantalla (`poses`) |
| `split_focus` | Lado | Un tercio de cámara y la pantalla en el resto (`split_focus_pose`, `grid_camera_ratio` 1/3) |
| `split_equal` | Lado | Mitad y mitad (`split_focus` con `grid_camera_ratio: 0.5`) |
| `cine_rail` | Lado | Un riel vertical de cámara y la pantalla al lado (`poses`) |
| `diptych` | Lado | Dos tarjetas: cámara y pantalla (`poses`) |
| `doors` | Lado | Dos puertas en 3D; la del lado de la cámara queda delante (`poses`) |
| `fullscreen` | `primary` | Una sola fuente a pantalla completa |

- **El lado** es el de `pip_position`, como lo lee Clipper (`*_left` → izquierda, `*_right` → derecha). La fila
  (`top_`/`bottom_`) no cuenta fuera de `pip`; devyat la escribe igual porque es donde puso su tarjeta.
- **`pip_aspect`, `pip_size` y `pip_radius`** se escriben siempre (son el estado del recuadro), pero sólo cuentan con
  `pip`.
- **`pip_reverse`** (la pantalla en el recuadro sobre la cámara) no se ofrece: Clipper lo dibuja, pero sobre la
  pantalla que se graba no hay nada útil que señalar. `grid` tampoco: no tiene un lado de cámara.
- **`fullscreen`:** con `primary: "screen"` es el tramo sin cámara (`video_source_id` = la pantalla, sin
  secundaria) y lleva `visible: false`; con `primary: "camera"`, la cámara sola (`video_source_id` = la cámara).
- **`rect`:** la cámara en fracciones de `screen.mov`, como en 1.6. Fuera de `pip` cae a menudo fuera de 0–1 (la
  pantalla se encoge a un lado). Es la geometría de Clipper recalculada en devyat con una cámara 16:9 supuesta:
  sólo orienta; Clipper coloca con sus enumerados.

Mientras graba, con `pip` devyat sigue mostrando el recuadro punteado; con otro layout, una tarjeta en la esquina de
`pip_position` con el reloj y un dibujo aproximado del render (sin la vuelta 3D de `doors` ni el seguimiento de cara
de `split_focus`), porque esos layouts encogen la pantalla y un marco encima sólo estorbaría. Proporción y tamaño se
eligen de un clic (una fila con las cuatro opciones), y una cuadrícula de 2 × 2 manda el recuadro a una esquina.

**Una línea por gesto.** devyat escribe cuando el recuadro lleva 300 ms quieto, con el `t` del momento en que se
asentó el último cambio. Varios clics seguidos (cuadrícula, proporción, tamaño) son una sola línea con el estado
final; ir y volver al estado ya escrito no escribe nada; el arrastre sólo cuenta al soltar. La primera línea
(`source: "recording"`) también espera a asentarse: si el recuadro cambia en los primeros 300 ms, lleva ese estado
y conserva el `t` del inicio. Así dos líneas seguidas distan al menos 300 ms y ningún tramo baja de 50 ms. Un cambio
en los últimos 300 ms antes de parar no se escribe.

**Uso sugerido en Clipper,** nada bloqueado: cada línea es un rango de `program_edit` con su `layout` (pantalla
como `video_source_id` y cámara como `secondary_video_source_id`, salvo `fullscreen` con `primary: "camera"`), su `pip_position` y,
con `split_equal`, `grid_camera_ratio: 0.5`, como ya hace `clock_inputs/group.rs`. Una sola línea que no sea `pip`
puede seguir sembrando sólo los ajustes del grupo o convertirse en un rango que cubre todo; lo decide Clipper. Una
línea con un `layout` que Clipper no conozca se lee como `pip` (sus campos 1.6 siguen ahí) o se salta.

### Adiciones 1.8 · devyat en Windows

devyat para Windows escribe la misma carpeta, el mismo manifest v3 y el mismo reloj, con otros contenedores. Lo que
graba la Mac no cambia en nada. **El nombre de cada archivo es `tracks[].relativePath`**: con esta revisión deja de
valer suponer `screen.mov` o buscar `sources/*.mov`, y donde este documento los nombra se entiende el archivo de esa
pista.

| Mac | Windows | Contenido en Windows |
| --- | --- | --- |
| `screen.mov`, `screen-N.mov` | `screen.mp4`, `screen-N.mp4` | MP4 fragmentado con H.264 o HEVC. En `screen.mp4`, `a:0` es el audio de la computadora en **AAC** |
| `sources/system.mov`, `sources/system-N.mov` | `sources/system.wav`, `sources/system-N.wav` | PCM de 16, 24 o 32 bits o float de 32, sin pérdida |
| `sources/mic.mov`, `sources/mic-N.mov` | `sources/mic.wav`, `sources/mic-N.wav` | Igual; la entrada de la voz o todas (1.5) |
| `mic.wav`, o `mic.caf` si pasa de ~4 GB | `mic.wav` siempre | PCM de 16 bits; pasa a RF64 en vez de a CAF |

- **Una sesión es de una sola familia:** o todas sus pistas son `.mov`, o la pantalla es `.mp4` y los respaldos
  `.wav`. Mezcladas, el manifest es inválido. `sources/mic.wav` (respaldo sin procesar) y `mic.wav` (la voz) son dos
  archivos distintos.
- **WAV y RF64:** pasado el límite de 4 GB la cabecera dice `RF64` con su `ds64` (EBU Tech 3306) y la extensión sigue
  siendo `.wav`. Hacer probe, como siempre. En una sesión que un corte dejó sin cerrar, la cabecera puede ir hasta un
  segundo atrás del archivo: lo que sigue hasta el final también es audio.
- **Los respaldos empiezan en el epoch,** también los que llegaron tarde: su muestra 0 es t=0 y donde no llegó nada
  hay silencio escrito, sin `start_time` ni empty edits. `firstPTS` dice cuándo empezó el audio de verdad y `gaps`
  dónde faltó. Un segmento `-N` lleva silencio desde el epoch hasta su `firstPTS`. Pueden terminar antes que la
  sesión, como en la Mac.
- **El reloj del dispositivo se sigue al de la sesión:** si se separan más de 2 ms sin que falte audio, cada buffer
  del respaldo gana o pierde como mucho un cuadro de cada 256 hasta alcanzarlo. Fuera de eso las muestras son las que
  entregó el dispositivo.
- **El audio de `screen.mp4` tiene pérdida.** Para análisis fino o una mezcla sin pérdida está `sources/system.wav`,
  que es la misma señal: se usa una de las dos, nunca ambas (§5).
- **`clock: "qpc"`** (`QueryPerformanceCounter`), con `epoch` y los tiempos exactos de las pistas en unidades de 100 ns
  (`timescale: 10000000`). Un `CMTime` se lee por su `timescale`, no por el valor de `clock`. Es informativo: la regla
  de la §3 es la misma.
- **`producerVersion`** es la versión de la app de Windows, que no sigue los números de build de la Mac.
- **Apps:** en los eventos `app` y donde el manifest o el preset llevan un bundle id, el valor es el AppUserModelID de
  la app si lo tiene y, si no, el nombre de su ejecutable en minúsculas (`chrome.exe`). Se compara entero y no se
  interpreta.
- **Pantallas:** `geometry.displayUUID` es la ruta estable del monitor en Windows, no un UUID. También se compara
  entera.
- **Teclado:** `cmd` es la tecla Windows, `opt` es Alt y `ctrl` es Ctrl. Copiar, cortar y pegar son Ctrl+C, Ctrl+X y
  Ctrl+V: `clipboard` ya lo dice con su `op`, y no hay que buscar `cmd` en `mods`. Un atajo que pregunte por «la tecla
  de comandos» debe aceptar `ctrl` en una sesión `qpc`.
- **`code` es el código virtual de Windows** (`VK_*`), no el de la Mac: en una sesión `qpc` se usa `key`, que tiene los
  mismos nombres en los dos sistemas. `combo` conserva los símbolos de la Mac (`⌃⇧P`; `⌘` es la tecla Windows y `⌥`
  es Alt), para que se lea igual.
- **`pt` y `geometry` van en puntos,** como en la Mac: píxeles físicos entre la escala de su pantalla
  (`pointPixelScale`), con origen en la esquina de la pantalla principal. Windows no tiene un plano así cuando las
  escalas difieren: devyat coloca cada pantalla junto a su vecina. `n` no cambia.
- **`gap` con `elevatedApp`:** Windows no deja ver el teclado ni el mouse mientras el frente es de una app con permisos
  de administrador. Un lector que no conoce el motivo lo trata como cualquier hueco.
- **No hay Fn:** la tecla no llega al sistema. El encabezado no lleva `modifierTracking` y `fn` nunca aparece en
  `mods`. El gesto sostenido de la §7.1 se hace con `ctrl`+`opt`, el alias que ya existe.
- **No hay ALAC:** `audioEncoding` sólo aparece en sesiones de la Mac.

**Qué necesita un lector 1.7:** aceptar los nombres de la tabla en su allowlist, resolver cada pista por
`relativePath` y leer AAC y RF64 por probe. `events.ndjson`, `highlights.json`, `scene.ndjson`, `midi.ndjson`,
`voiceRendering`, `project` y la regla de `completed` no cambian.

## 3. Reloj: la regla única

```text
v3:      T_sesión = T_archivo          (para TODOS los archivos de la sesión y para t/1e6 de los eventos)
v1/v2:   T_sesión = T_archivo + track.firstPTS
```

- Todos los archivos v3 empiezan en el mismo instante (`timeOrigin:
  "sessionEpoch"`). El segundo 12.5 de `screen.mov` es el 12.5 de `mic.wav`,
  de `sources/system.mov` y de un evento con `t = 12500000`.
- Una pista que empezó después trae un empty edit. ffprobe lo reporta como
  `start_time` (ejemplo real: video `0.000000`, audio de la compu
  `0.300687`). **Respetar `start_time`**; al extraer audio suelto para análisis,
  materializar el hueco (`aresample=async=1:first_pts=0` o `adelay`) en vez de
  asumir 0.
- `mic.wav` no tiene `start_time`: su muestra 0 es t=0 y dura exactamente
  `manifest.duration`. Es la forma más simple de consumir la voz.
- El primer cuadro de pantalla se sostiene desde t=0 (`firstFrameHeld`).
- Pantallas VFR: leer PTS del archivo; no reconstruir tiempos con FPS nominal.
- `createdAt`/`endedAt` son hora civil: para ordenar y agrupar sesiones, no
  para sincronizar (en una sesión real difirieron 219 s del offset acústico).
- **Duraciones**: `manifest.duration` es el fin de sesión. El stream de video
  puede medir hasta **un cuadro menos** (el último cuadro se sostiene hasta el
  final; ffprobe calcula la duración del stream de otra forma) y el audio
  puede terminar antes. Tolerancia: ≤ 1 cuadro de salida o ≤ 50 ms; más que
  eso merece diagnóstico. Origen común no implica que cada stream tenga un
  sample en t=0.
- **Derivados**: `mic.wav` siempre empieza en t=0 de sesión, también al
  regenerarlo desde una sesión v1/v2 con la CLI (el exportador ya aplicó los
  `firstPTS`). No sumarle offsets otra vez.

## 4. Manifest v3

Ejemplo recortado de una sesión real del formato:

```json
{
  "schemaVersion": 3, "producer": "devyat", "producerVersion": "0.3.0",
  "sessionID": "DED6FCD1-7019-42E1-835E-C25896147A7F", "status": "completed",
  "createdAt": "2026-10-23T18:00:00Z", "endedAt": "2026-10-23T18:12:31Z",
  "clock": "coremedia-host-clock", "timeOrigin": "sessionEpoch",
  "epoch": {"value": 123456789000, "timescale": 1000000000},
  "duration": {"value": 751200, "timescale": 1000},
  "captureSource": "display:…", "width": 3024, "height": 1964,
  "screenAudio": {"state": "embedded", "method": "live", "sourceTrackID": "systemAudio"},
  "tracks": [
    {"id": "screen", "kind": "screen", "relativePath": "screen.mov", "width": 3024, "height": 1964,
     "geometry": {"x": 0, "y": 0, "width": 1512, "height": 982, "pointPixelScale": 2},
     "firstPTS": {"value": 21, "timescale": 100}, "firstFrameHeld": true, "acceptedSamples": 9120, "droppedSamples": 0},
    {"id": "systemAudio", "kind": "systemAudio", "relativePath": "sources/system.mov", "segment": 1,
     "sampleRate": 48000, "channels": 2, "includeInMix": true, "useForSync": false},
    {"id": "microphone", "kind": "microphone", "relativePath": "sources/mic.mov", "segment": 1,
     "sampleRate": 48000, "channels": 6, "includeInMix": true, "useForSync": true,
     "gaps": [{"start": {"value": 4012, "timescale": 1000}, "end": {"value": 4377, "timescale": 1000}}]}
  ],
  "canvases": [{"id": "…", "name": "terminal", "trackID": "screen", "rect": [0, 0, 0.5, 1]}],
  "outputs": {
    "voice": "mic.wav",
    "voiceRendering": {"channel": 0, "channels": 1, "level": "auto", "appliedGainDB": 14.5, "targetDB": -12,
                       "measuredSpeechDB": -26.5, "limiterCeilingDB": -1, "limitedSamples": 312},
    "events": "events.ndjson", "eventCount": 4810, "highlights": "highlights.json"
  },
  "preset": {"…": "snapshot completo de la configuración usada"},
  "warnings": [], "failure": null
}
```

Campos que el importador usa:

| Campo | Uso |
| --- | --- |
| `schemaVersion`, `producer`, `status` | Aceptar 1–3 de `devyat`. Importación normal sólo `completed`; el resto con revisión |
| `sessionID` + `track.id` | Identidad estable: importar dos veces no duplica fuentes |
| `timeOrigin`, `epoch`, `duration` | §3. `duration` = largo de `screen.mov` y de `mic.wav` |
| `tracks[].kind/relativePath` | Qué archivo es qué. Varias pantallas; audio en segmentos (`segment` 1, 2…) |
| `tracks[].includeInMix/useForSync` | Sugerencias: el micrófono es referencia de sync; su `includeInMix` es `false` en preset Multicam |
| `tracks[].gaps`, `issue` | Huecos sin audio y por qué una pista terminó antes: mostrar en diagnóstico |
| `tracks[].geometry`, `width/height` | Mapear coordenadas de eventos (`pt`) al cuadro |
| `screenAudio` | `embedded` (live o remux) = `screen.mov` trae el audio de la compu completo. `noSamples` = no sonó nada. `notRequested` = apagado. `failed`/`noOverlap` = usar `sources/system.mov` |
| `canvases` | Recortes con nombre (normalizados, origen arriba-izquierda) sobre `trackID` |
| `outputs.voiceRendering` | `mic.wav` está procesado (entrada elegida, ganancia, limitador). Para análisis acústico fino usar `sources/mic.mov` |
| `outputs.voice` | Un **derivado**, no un track: identidad lógica `sessionID + "output:voice"`, depende de todos los `microphone*` y de `voiceRendering`. Si falta, informar; no downmixear seis entradas en silencio |
| `tracks[].activity`, `activityThresholdDB` | Rangos (tiempo de sesión, ms) donde la pista tiene señal: computadora > −50 dBFS, voz > −45 dBFS en la entrada elegida antes de ganancia. Cierre tras 300 ms bajo el umbral; blips < 50 ms descartados. Calculado gratis con los picos de cada buffer al grabar; sirve para conservar “suena la compu” sin decodificar el archivo |
| `outputs.events/highlights` | §7 |
| `warnings`, `failure` | Mostrar al usuario |
| `project` (opcional, 1.2) | `{"version": 1, "name": "debloateando mi tele", "country": "MX"}`: proyecto y país que el usuario eligió antes, durante o después de grabar, tal como los escribió. Sugerencia para agrupar o elegir proyecto; ausente = sesión sin proyecto. Una `version` mayor puede traer más campos: ignorar los desconocidos |

### Finalización e inmovilidad (1.2)

- `status: completed` es la **última** escritura de devyat en la sesión. Antes
  se cierran todos los writers y derivados (`mic.wav`, `highlights.json`), se
  sincronizan todos los archivos a disco y, si hay proyecto, se renombra la
  carpeta con un rename atómico que nunca reemplaza otra. Después el manifest
  se reemplaza en un solo rename atómico.
- Una interrupción en cualquier punto deja `finalizing` (quizá ya con el
  nombre nuevo), nunca un `completed` a medias. Esas sesiones se tratan como
  incompletas.
- Un bundle `completed` sólo cambia `project` mediante
  `stalker-coordinated-retitle/1`, coordinado por nüün. `archived:false` no es
  autorización: se requieren FDs heredados con exclusión editor/catálogo,
  ausencia de archivo histórico, planes/jobs y referencias/colas, y CAS crudo.
  devyat es el único escritor del manifest y basename; no toca media, eventos,
  reloj ni UUID. UI y CLI usan la misma operación; tags del catálogo no entran.
- Manifest/rename/registro forman una operación **recuperable**, no una única
  transacción atómica entre archivos. Journal durable por operation_id y hash
  del request completo; `status` es sólo lectura. Tras crash parcial se conserva
  `pending` hasta recuperación explícita bajo los mismos locks. Éxito exige
  manifest/ruta/registro sincronizados y resultado durable verificable.
- Clipper bloquea cualquier referencia incluso sin `in_use`; no se cambia
  una sesión ya importada ni se adopta/reenlaza una revisión editorial en
  silencio. Revisión publicada por devyat = SHA-256 **crudo** anterior/nuevo,
  distinto del digest canónico de nüün y de `revision` de asset/membresía.
  La recuperación CLI de voz/pantalla/highlights sigue escribiendo fuera.
- [Protocolo](https://github.com/nu9ve/n-creator-utils/blob/master/docs/contracts/stalker-retitle-v1.md): nüün actual
  recupera `status:pending` bajo ambos locks, revalidando origen/destino y
  repitiendo apply con el mismo ID. Se verificó también con las apps instaladas;
  un resultado parcial sigue sin publicarse como éxito.
- Si alguien edita un bundle ya completo (a mano o con otra herramienta), el
  digest de su manifest cambia y n-creator-utils lo reporta como no archivado
  (`archived: false`) hasta archivarlo de nuevo. Clipper no escribe dentro del
  bundle.

### Revisión explícita de project sobre copia nueva · 2026-10-29

Una sesión archivada o referenciada conserva su bundle original intacto.
El retitle in-place anterior sigue bloqueado, incluso con `archived:false`
o el mismo UUID. Nüün publica mediante su CLI explícita:

```sh
nu9ve media publish-revision OPERATION_UUID ASSET_UUID REVISION_ANTERIOR --archive ARCHIVE --project '{"version":1,"name":"corregido","country":"mx"}'
nu9ve media asset-revisions ASSET_UUID
nu9ve media handoff ASSET_UUID --volume-id ARCHIVE_UUID
clipper library adopt-revision PROYECTO ASSET_UUID HANDOFF.json --from-revision REVISION_ANTERIOR
clipper library adopt-revision PROYECTO ASSET_UUID HANDOFF.json --from-revision REVISION_ANTERIOR --apply --operation-id UUID_DEL_PLAN
```

Nüün crea primero una copia completa en una ruta distinta del archivo
seleccionado; llama al escritor devyat existente con esa ruta nueva, el
CAS crudo y FDs editor/catálogo. devyat conserva locks y journal por ID,
modifica únicamente `project` y calcula el basename. No se introduce otra
capability ni un bypass por UUID. Los miembros y bytes restantes, voz,
eventos, epoch, zona civil y campos opcionales desconocidos se conservan.

La publicación durable de asset/revisión, historial y recibos verificados
pertenece a nüün. Conserva ambos manifests, ambas revisiones/ubicaciones y
el mismo asset/session/proyecto de catálogo/perfil. devyat no escribe el
catálogo ni proyectos editoriales. `published` no significa `adopted`.
Clipper muestra el plan y adopta sólo mediante solicitud explícita con CAS;
sus colas antiguas siguen fijando la revisión anterior y bloqueando retiro.
Fallos mantienen ambas copias; no hay liberación automática ni ACK editorial
inferido desde `stalker-retitle-result/1`.

Si el productor está ausente/incompatible o su publicación no puede
verificarse, se bloquea esa operación con su error, sin mutar el original.
Una integración conocida offline conserva dependencias desconocidas para
operaciones destructivas. Captura, finalización, inspección y recuperación
locales no consultan estas integraciones. La UI descubre capacidades fuera
del camino de captura, oculta retitle/consulta de archivo sin soporte y
oculta abrir nüün si la app no existe. No instala ni inicia apps al descubrir.

[Secuencia común, recuperación y recibos](https://github.com/nu9ve/n-creator-utils/blob/master/docs/contracts/media-library-v1.md#publicación-explícita-de-revisión-project-only).

## 5. Audio: qué mezclar

- `screen.mov:a:0` y `sources/system.mov` son **la misma señal**. Usar una
  sola. Recomendado: `screen.mov:a:0` (va pegado al video).
- `mic.wav` es la voz lista: entrada elegida de la interfaz en mono, ganancia
  fija o automática (una sola ganancia por toma, objetivo típico -12 dBFS de
  nivel de habla) y limitador a -1 dBFS. Sin reducción de ruido, compresión ni
  AGC. Clipper puede aplicar su propio procesamiento encima.
- `sources/mic.mov` es crudo: la entrada de la voz en mono o, si se pidió,
  todas (por ejemplo 6 de una Komplete Audio 6); ver `tracks[].inputs`. No
  importarlo por defecto.
- El micrófono **nunca** está dentro de `screen.mov`.
- Mezcla por defecto sugerida:
  - Tutorial: `mic.wav` + audio de la compu.
  - Multicam: voz de la cámara master + audio de la compu; `mic.wav` fuera.
- `includeInMix`/`useForSync` son **sugerencias** del preset. El modo
  editorial que elija Clipper manda: con cámara externa el micrófono de
  devyat queda fuera aunque diga `includeInMix: true`.
- Validar que exista el stream anunciado (por ejemplo `screen.mov:a:0` con
  `screenAudio.state = embedded`) en vez de confiar sólo en el manifest.
- Tipos de ausencia distintos: `screenAudio.noSamples` (no sonó nada),
  `notRequested` (apagado), una pista con `issue` (se cerró antes), `gaps`
  (huecos dentro de una pista). Un `gap` de micrófono no se usa para
  correlación, pero no borra audio de computadora ni eventos.

Clipper hoy tiene `audio_policy` `master_only` y `master_with_source_edges`
(`models.py:909`); ninguna produce “voz de cámara + audio de la compu de la
pantalla”. Hace falta una política explícita opt-in (propuesta
`explicit_mix`, §8) sin cambiar la semántica de las existentes.

## 6. Sincronizar con cámaras externas

devyat y una cámara tienen relojes distintos; se alinean por audio.

1. **Al grabar**: preset Multicam, micrófono encendido (`mic.wav`) y la cámara
   grabando su propio audio. Un aplauso al inicio ayuda pero no es
   obligatorio: el pipeline de Clipper (`sync-v2-robust-envelope`,
   `sync.py`) correlaciona envolventes.
2. **Referencia**: correlacionar `mic.wav` contra el audio de la cámara. No
   usar el audio de la compu salvo que la cámara lo haya oído por altavoces
   (`useForSync: false`). La ganancia y el limitador de `mic.wav` no afectan a
   la correlación por envolvente.
3. **Un reloj por vínculo sesión → master**: con origen común, el offset y
   escala editoriales de `mic.wav` se aplican también a `screen.mov`,
   `screen-N.mov`, `sources/*.mov` y los eventos:

   ```text
   T_master = offset + escala × T_sesión
   T_sesión = T_mic.wav = T_screen.mov = t_evento/1e6
   ```

   En v1/v2 había que sumar el `firstPTS` de cada archivo. Verificar el signo
   con fixtures de offset positivo y negativo contra la convención
   `master_start/source_start` de `SourcePlacement`.
4. **Roles**: la cámara principal es `main_camera` y master de audio;
   `screen.mov` es `screen` (video + audio de la compu en el plan de mezcla);
   `mic.wav` es la referencia de sync, no una fuente de mezcla.
5. **Drift**: el reloj común elimina el drift entre archivos de devyat, no
   el de la cámara. Clipper CLI/TUI puede estimar un reloj afín bajo sus
   puertas PCM de confianza. Escala legacy = 1; el master no se retima.
   Esta transformación pertenece al editor: no cambia epoch, media, pistas,
   voz, eventos ni tiempos crudos del bundle. [Autoridad y límites](https://github.com/nu9ve/clipper/blob/main/docs/multicam-sync.md#corrección-afín-clitui).
6. **Sin cámara**: no hay sync que hacer; `mic.wav` es `audio_master` y todo
   ya está alineado.
7. **Varias sesiones de devyat en un proyecto**: cada una tiene su propio
   epoch; nunca compartir offsets entre sesiones. “Un offset” significa uno
   por vínculo **sesión ↔ master de grupo**, no uno global del proyecto.
8. **Resolución**: Clipper añade refinamiento PCM local a matches resueltos
   y valida ventanas separadas para el ajuste afín. No garantiza precisión
   acústica universal de muestra; ver el contrato de sync enlazado arriba.

## 7. Eventos de teclado y mouse

Opcionales; muchas sesiones no los tendrán. Esquema completo, privacidad y
recetas en [input-events.md](input-events.md). Lo esencial:

- `events.ndjson`: encabezado + un evento JSON por línea, **en orden de `t`**
  (encabezado `ordered: true`; versiones previas a esta revisión podían
  escribir un `scroll` tarde, así que ordenar de forma estable sigue siendo
  correcto). `t` en µs desde el epoch → `t/1e6` es tiempo de sesión.
  Coordenadas `n` normalizadas 0..1 sobre la pantalla `track`, y `pt` en
  puntos globales.
- Señales independientes y opt-in en el encabezado: `keyboard`, `clicks`,
  `scroll`, `cursor`, `clipboard`. Una señal apagada no produce eventos: no
  confundir “no registrado” con “no ocurrió”.
- `clipboard`: `copy`/`cut`/`paste`/`change` con `clip` (identidad del
  contenido: el triple ⌘C repite el id y cada pegado lleva el id de lo
  pegado), tipos, nombres+extensión de archivos (sin rutas ni pesos),
  tamaño del texto y, sólo si se eligió, una vista previa de 80 caracteres.
  `redacted` indica contenido oculto o con pinta de secreto.
- `fn` ya no aparece en flechas, F-keys, inicio/fin, re/av pág ni suprimir
  (macOS lo añadía sin pulsarlo).
- `highlights.json`: `typingRuns` (con `text` y `submitted`), `shortcuts`
  (`combo` tipo “⇧⌘P”), `keySequences` (“↓ ↓ ↓ ⏎”), `clickBursts`,
  `modifiedClicks` (“⌘+clic”), `clipboard` (copias con `repeats` y sus
  `pastes`), `apps` (rangos por app) y `gaps`. `typingRuns` sólo guarda
  inicio/fin y texto final: para ritmo, pausas y borrados leer el log.
- `gaps` marca dónde **no** se registró nada (contraseñas, apps excluidas):
  no inventar overlays ahí.
- El nivel `shortcuts` guarda el ritmo de tecleo sin texto (`typing`); el
  nivel `all` guarda caracteres.

### 7.1 Modificadores sostenidos (revisión 1.4)

Encabezado opcional `modifierTracking: "physical-fn/1"` cuando se captura
teclado. `mods` es un snapshot completo, no una lista de teclas nuevas;
`mods: []` libera todo. `phase`, `code` y `key` opcionales indican el cambio
agregado del modificador (`key: "ctrl"|"opt"|"shift"|"cmd"|"fn"`).
Ctrl izquierda/derecha comparten estado: soltar una con otra aún abajo no
produce un falso `up`. Fn sólo se considera físico tras `flagsChanged` de
su código 63; no se infiere de flechas ni F-keys. Una Fn ya sostenida al
iniciar o tras un gap exige soltar y volver a presionar para armar el gesto.
No hay snapshots iniciales garantizados ni flancos recuperados de un gap.
Con cursor habilitado, `mods` incluye `pt` y, dentro de una fuente, `n`/`track`:
se puede centrar el zoom aunque no haya movimiento después del gesto.
Con cursor apagado no se añade posición a modificadores.

Consumidor propuesto (aliases revisados 2026-10-29): aceptar snapshots `mods`
exactamente `ctrl`+`fn` **o** `ctrl`+`opt`, configurables, para el mismo efecto;
el orden de presión no importa. Una tecla sola o `ctrl`+`opt`+`fn` no activan.
Cada liberación/cambio de alias separa intervalos; no unir pausas cortas.
Terminar al faltar cualquiera o añadir otro modificador, en `app`, `gap`,
fin de sesión o de rango/corte visible. Seguir `move` del mismo
track y aplicar la proyección de fuente/grupo/cortes/layout. No inferir el
gesto de `key.mods` ni de `modifiedClicks`. Documentación y fixture para
implementarlo: [gesto sostenido](input-events.md#ctrlfn-mantenidos-para-zoom-y-seguimiento).
**Clipper CLI/TUI ya genera este efecto, opt-in, para Ctrl+Fn y Ctrl+Option.**
[Reglas actuales](https://github.com/nu9ve/clipper/blob/main/docs/dynamic-framing.md#zoom-sostenido-del-cursor)
y [evidencia corta real](https://github.com/nu9ve/clipper/blob/main/docs/2026-10-29-held-cursor-zoom.md).
Studio no incorpora controles de este efecto.
Capturas reales del 29 de octubre
confirman ambos aliases y dos gestos separados entre rachas. El efecto manual
tiene prioridad propuesta sobre rachas: los clics dentro no duplican el zoom.
El zoom por rachas de Clipper tiene umbrales propios y no equivale a
`highlights.clickBursts`. Nüün archiva estos bytes sin interpretarlos;
identidad, retitle, naming, reloj y audio conservan sus contratos.

## 8. Features configurables en Clipper (propuesta)

Principio: **nada se activa por defecto**. Importar una sesión de devyat sólo
crea fuentes, sync y mezcla. Overlays y zooms son sugerencias que el usuario
habilita, por tipo y por rango.

Resolución con los scopes que Clipper ya tiene (workspace → proyecto →
item/grupo → escena):

```jsonc
// clipper.config.json (workspace) o clipper-project.json (proyecto)
{
  "stalker": {
    "import": {
      "voice": "mic.wav",              // "mic.wav" | "none"
      "computer_audio": "screen",      // "screen" (screen.mov:a:0) | "system" (sources/system.mov) | "none"
      "canvases": true,                // importar vistas como recortes con nombre
      "events": "suggest"              // "off" | "suggest" (crea sugerencias en review) 
    },
    "overlays": {
      "keys":     {"enabled": false, "kinds": ["shortcuts", "sequences"], "hold_s": 1.0, "merge_gap_s": 0.3,
                   "apps": [], "exclude_apps": []},
      "commands": {"enabled": false, "apps": ["com.apple.Terminal", "com.googlecode.iterm2"],
                   "submitted_only": true, "max_chars": 80},
      "clicks":   {"ripple": false, "zoom_on_modified_click": false, "zoom_on_burst": false},
      "typing_sound": false,
      "cursor_follow": false
    }
  }
}
```

Granularidad que el usuario necesita:

- **Por tipo**: activar sólo comandos de terminal, o sólo atajos, o sólo
  zooms en ⌘+clic.
- **Por rango**: aplicar sólo en ciertos segmentos. Propuesta: las
  sugerencias se materializan como escenas `overlay-scenes/1` con
  `status: "review"` y `enabled: false`, ancladas en `source_ranges` de
  `screen.mov`; el usuario las habilita una por una o por rango (“activar
  overlays de teclas entre 2:10 y 4:30”) desde CLI/TUI. Así se reutiliza la
  proyección a través de cortes que ya existe (`overlay_timeline`).
- **Por app**: filtrar por `app` del highlight (sólo Terminal, sólo VS Code).
- **Nada**: sesiones sin eventos o con `events: "off"` no generan nada.

Mapeo de señales (detalle en [input-events.md](input-events.md#recetas-para-clipper)):

| Señal | Efecto | Pieza de Clipper |
| --- | --- | --- |
| `typingRuns` con `submitted` en terminal | Diálogo grande que teclea el comando al ritmo real | `window.dialog` con tecleo, sonido `terminal` |
| `shortcuts` | Píldora “⇧⌘P” | template nuevo `keys.caster` |
| `keySequences` | Teclas acumulándose “↓ ↓ ↓ ⏎” | `keys.caster` modo secuencia |
| teclas crudas | Golpes de tecleo exactos | `motion_sound` |
| `modifiedClicks` | Zoom al punto | acento `punch_in` (`dynamic_framing.py`) con centro `n` |
| `clickBursts` | Énfasis corto | acento `snap_in` |
| clic | Onda en el punto | template nuevo `cursor.ripple`, `placement.point = n` |
| `move` | Seguir el cursor | futuro, sobre `dynamic_framing` |
| `apps` | Capítulos/señales | `editorial_context` |

Coordenadas: `n` es del cuadro original de `screen.mov`. Si Clipper recorta,
hace zoom o compone (PiP, grid, canvas), debe transformar `n` con el mismo
crop/zoom/layout antes de dibujar (en `overlays.md` §9 esa proyección figura
como parcial).

## 9. Importador propuesto

1. Validar `producer`, `schemaVersion` 1–3 y `status`.
2. Resolver y validar rutas (§2). Probe de cada archivo: streams, duraciones,
   sample rates, `start_time`.
3. Identidad `sessionID` + `track.id`; firmas de todos los archivos usados,
   manifest incluido; invalidar placements/previews si cambian.
4. Crear fuentes con los roles de §2 según el caso (Tutorial/Multicam/sólo
   pantalla), detectado por `preset.microphonePurpose` y por la presencia de
   cámaras en el proyecto.
5. Agrupar como una captura: las fuentes de una sesión comparten origen; no
   crear un `SyncGroup` por audio.
6. Si hay cámara: sync `mic.wav` ↔ cámara y propagar el offset (§6).
7. Plan de mezcla explícito (§5) sin re-sync al cambiarlo.
8. Opcional: `canvases` como recortes; eventos como sugerencias (§8).
9. Reporte (`--dry-run`) con todo lo anterior, avisos del manifest, `gaps` e
   `issue` de cada pista.

## 10. Fixtures y cómo probar

Generar sesiones sintéticas v3 desde el repo de devyat:

```sh
cd <checkout de devyat>
DEVYAT_KEEP_DIR=/tmp/devyat-fixtures swift test --filter "everyFileShares|inputLogProduces|voiceFileUsesInput1|microphoneFormatChange"
swift run devyat-session info /tmp/devyat-fixtures/<carpeta>.devyat
```

| Fixture | Qué ejercita |
| --- | --- |
| `origin.devyat` | Origen común; audio de la compu que empieza a 0.3007 s; voz a 0.1 s; tonos distintos (880/440 Hz); `activity` en ambas pistas |
| `events.devyat` | `events.ndjson` + `highlights.json` (atajo, comando con ⏎, ⌘+clic, triple ⌘C de un video y una carpeta con dos pegados) y una línea cortada |
| `voice-input1.devyat` | Interfaz de 2 entradas; `mic.wav` = entrada 1 llevada a -12 dB; `voiceRendering` |
| `segments.devyat` | Micrófono que cambia a 44.1 kHz mono: `sources/mic-2.mov` y `mic.wav` continuo |

Además se necesitan fixtures del lado de Clipper: cámara con offset ±,
cámara que empieza tarde o termina temprano, sesión v2/v1, mezcla final sin
micrófono duplicado y paridad preview/export con los mismos cortes.

## Respuesta a la revisión de Clipper (2026-10-23)

Sobre las 12 precisiones de `clipper/docs/2026-10-23-stalker-integration-review.md`:

| # | Tema | Acuerdo |
| --- | --- | --- |
| 1 | Importar vs opt-in | “Nada se activa” aplica a efectos de eventos. Importar sí prepara sync y mezcla del bundle nuevo; grupos legacy no cambian de política sin confirmación |
| 2 | Nombres legacy | v1/v2: `screen.mov`, `systemAudio.mov`, `microphone.mov`. La allowlist v3 sólo aplica a v3 |
| 3 | Voz derivada | §4: identidad `output:voice` propia, dependencias declaradas |
| 4 | Reloj de derivados | §3: `mic.wav` siempre en t=0 de sesión |
| 5 | Hints | §5: el modo editorial manda sobre `includeInMix` |
| 6 | Archivo vs señal | §5: una representación del audio de computadora por sesión; validar el stream |
| 7 | Alcance del offset | §6: por vínculo sesión↔grupo; drift según la política de Clipper |
| 8 | Anclas de grupo | Las escenas guardan procedencia en tiempo de sesión y Clipper proyecta por grupo (ya implementado así en Clipper) |
| 9 | Ritmo de tecleo | §7: usar el log, no interpolar `typingRuns` |
| 10 | Tipos de gap | §5 y §7 |
| 11 | Validación de eventos | Validar schema, timescale, tipos y rangos; sólo una última línea truncada es tolerable |
| 12 | QA de captura | Sigue pendiente en devyat: ver [estado](estado.md#mac) |

## Cambios

| Fecha | Versión | Cambio |
| --- | --- | --- |
| 2026-12-28 | 1.9 (pide lectores que acepten los dos nombres) | La app deja de llamarse Stalker: `.devyat`, `producer: "devyat"`, `devyat-events/1`, `devyat-highlights/1`, `devyat_fecha` y `_DEVYAT_` en el nombre de media. Las sesiones de antes conservan los suyos, también al cambiar de proyecto. Medios, reloj y campos sin cambios |
| 2026-12-23 | 1.8 (compatible) | devyat en Windows: `screen*.mp4` con el audio de la compu en AAC, respaldos `sources/*.wav` (RF64 al pasar de 4 GB) con su muestra 0 en el epoch, y `mic.wav` en RF64 en vez de `mic.caf`; el nombre de cada archivo sale de `tracks[].relativePath`. `clock: "qpc"`; apps por AppUserModelID o ejecutable; `cmd` es la tecla Windows, el portapapeles va con Ctrl y no hay Fn. Las sesiones de la Mac no cambian |
| 2026-12-15 | 1.7 (compatible) | Build 39: `pip_layout` lleva `layout` (los de `program_edit` de Clipper que dibuja en horizontal: `pip`, `pip_center`, `split_focus`, `split_equal`, `cine_rail`, `diptych`, `doors`, `fullscreen`) y `primary` con `fullscreen`; `visible: false` es «sin cámara en este tramo»; una línea por gesto con anti-rebote de 300 ms. Respuestas a las tres preguntas de Clipper en sus Notas. Manifest, reloj y medios sin cambios |
| 2026-12-14 | 1.6 (compatible) | Build 31: `scene.ndjson` y `midi.ndjson` documentados; `pip_layout` dice dónde estaba la cámara de multicam al grabar, con los valores de Clipper, para su layout inicial; los clics sobre ventanas de devyat no van a `events.ndjson`. Manifest, reloj y medios sin cambios |
| 2026-11-27 | 1.5 (compatible) | Build 10: `sources/mic*.mov` guarda por defecto sólo la entrada de la voz (mono); `preset.backupAllInputs` conserva todas. Campos opcionales `tracks[].inputs` y `deviceChannels`. `mic.wav`, reloj y nombres sin cambios |
| 2026-10-28 | 1.4 (compatible) | Build 7: snapshots `mods` con flancos agregados y ancla de cursor opcionales; `modifierTracking`, Fn físico, reset en gaps; contrato de Ctrl+Fn sostenido para Clipper (pendiente al publicar; adoptado después, ver Notas). Rachas derivadas cierran al cambiar app/gap. |
| 2026-10-28 | 1.3 (coordinación, sin cambio de media) | Retitle de completed exige nüün + FDs editor/catálogo + CAS; journal durable e idempotencia, recuperación pending ya despachada por nüün actualizado. Campos opcionales del manifest conservados. |
| 2026-10-28 | 1.3 (compatible) | devyat 0.5: respaldos ALAC opcionales verificados antes de completar, `audioEncoding`, `epochWallClock`/`captureTimeZone` y `app.pid` opcionales. Liberación delegada a nüün; nombres, reloj de media y schemas sin cambios |
| 2026-10-23 | `devyat-clipper/1` | Primera versión: manifest v3, origen común, `mic.wav` procesado con `voiceRendering`, eventos y highlights, canvases, propuesta de features opt-in |
| 2026-10-25 | 1.2 (compatible) | El nombre de la carpeta no es identidad (validar por `manifest.json`: `producer`, `sessionID` como UUID). Campo opcional `project` (`version`, `name`, `country`). Con proyecto, la carpeta toma el nombre de media de n-creator-utils antes de `completed`. Finalización e inmovilidad de `completed` documentadas. Biblioteca por defecto `~/Movies/devyat`. Reloj, pistas, audio e internos sin cambios |
| 2026-10-23 | 1.1 (compatible) | Eventos en orden garantizado (`ordered`); sin `fn` implícito; señales separadas en el encabezado (`clicks`, `scroll`, `cursor`, `clipboard`); eventos y highlights de portapapeles; `tracks[].activity`; precisiones de duración, derivados, hints, ausencias y alcance del offset |

## Notas de Clipper

### 2026-12-24 · 1.8
Estado: implementado en la CLI, el TUI y el motor `clipper-core`, en Windows y en la Mac. Sin preguntas para devyat.
Detalle:
- El nombre de cada pista sale de `tracks[].relativePath`, en una de las dos familias: `.mov`, o `.mp4` con respaldos
  `.wav`. Una sesión que las mezcla se rechaza.
- Lo tecleado en las terminales de Windows cuenta como terminal al agruparlo. El recuadro de la cámara se siembra
  igual desde `screen.mp4`.
- Una pista que no pasa de −60 dBFS no se transcribe: queda como transcripción vacía. Un micrófono abierto sin voz ya
  no trae frases inventadas.
- Verificado con una sesión real grabada en Windows el 24 dic (pantalla `.mp4`, `mic.wav` y respaldos `.wav`), sobre
  una copia. Las sesiones `.mov` se comprobaron con fixtures; falta repetirlo en la Mac.
Límites de Clipper: sin probar una sesión de Windows con cámara (`pip_layout` real) ni un `mic.wav` en RF64. Retitular
y liberar media dependen de nüün, que todavía no tiene esas funciones en Windows.
Referencias: Clipper `core/src/rpc_writes/stalker_session.rs`, `core/src/rpc_writes/stalker_pip.rs`,
`src/clipper_tui/stalker.py`, `docs/stalker-integration.md`, `docs/windows.md`.

### 2026-12-15 · 1.7
Estado: implementado en CLI/TUI (motor `clipper-core`); sin commit todavía en Clipper. Preguntas abajo.
Detalle:
- Cada línea `pip_layout` es un rango de `program_edit` con su `layout`: la pantalla en `video_source_id`, la
  cámara en `secondary_video_source_id` y `pip_position` (de ahí el lado), el audio del master y la nota
  «grabado en devyat». `fullscreen` con `primary: "screen"` lleva sólo la pantalla; con `primary: "camera"`,
  sólo la cámara. `pip_aspect` va sólo con `pip`.
- `visible: false` se lee como `fullscreen` de la pantalla, diga lo que diga `layout`. Un `fullscreen` visible
  sin `primary` se salta. Un `layout` que Clipper no conoce se lee como `pip` con sus campos 1.6. `pip` sigue
  pidiendo esquina, proporción y tamaño; los layouts con lado, `pip_position`; `pip_center` y `fullscreen`, nada.
- `split_equal`: el rango no lleva `grid_camera_ratio`, porque `ProgramEditSegment` no tiene ese campo; el
  nombre basta y `clock_inputs/group.rs` lo compone como `split_focus` a 0.5.
- **Una sola línea que no es `pip`** se vuelve un rango que cubre todo lo que cubren pantalla y cámara: los
  ajustes del grupo sólo saben de esquina, proporción y tamaño. Una sola línea `pip` sigue sembrando los ajustes
  de la cámara master, como en 1.6.
- La primera línea vale desde 0 aunque traiga `t > 0`; sin cambios.
- Verificado con fixtures 1.7 sin medios (`tests/fixtures/devyat-scene/layouts.devyat` y `split.devyat`) y con
  las cuatro grabaciones reales de `~/Movies/devyat`, que sólo tienen líneas 1.6: se leen igual que con el lector
  1.6 (20 líneas, todas `pip`). No hay todavía una grabación real de la build 40 con cambios de layout.
Límites de Clipper: sin tamaño por rango (el de la primera línea que lo trae va a la cámara); `rect`, `canvas` y
`pip_radius` no se usan para colocar; con dos sesiones de devyat en un grupo no se siembra nada; un rango
`fullscreen` no tiene esquina que mover en el editor de waveform.
Preguntas para devyat:
1. Sobre un cuadro vertical devyat ofrece sólo `pip` y `fullscreen`. Si la persona graba en horizontal y el
   proyecto de Clipper sale en vertical (Story), Clipper recibe layouts que su compositor vertical no dibuja
   igual. ¿Basta con que Clipper los aplique y la persona los cambie, o devyat debería anotar en la línea el
   cuadro para el que eligió el layout más allá de `canvas`?
2. `fullscreen` con `primary: "camera"` lleva `visible: true`. ¿Se mantendrá así? Clipper lo lee por `primary`,
   no por `visible`.
Referencias: Clipper `core/src/rpc_writes/stalker_session.rs` (`pip_line`, `SCENE_LAYOUTS`),
`core/src/rpc_writes/stalker_pip.rs` (`segment`), `docs/stalker-integration.md#layouts-del-recuadro-contrato-17-15-dic-2026`.

#### Respuestas de devyat · 2026-12-20 (revisión 1.7)
1. **Proyecto vertical de una grabación horizontal: basta con que Clipper los aplique y la persona los cambie.**
   devyat no suma un campo: `canvas` ya dice para qué cuadro se eligió el layout (`source`, `hd_1080p` o
   `hd_4_3`), y el layout es un punto de partida, no una orden. Si el cuadro del proyecto no tiene la orientación de
   `canvas`, Clipper puede leer el tramo como mejor lo dibuje en ese cuadro: un layout que su compositor vertical no
   tiene, como `pip` con sus campos 1.6 (esquina, proporción y tamaño siguen en la línea), y `fullscreen` igual que
   siempre, por `primary`. Sin cambio de revisión.
2. **Sí, se mantiene.** `visible` dice si el tramo muestra la cámara: `fullscreen` con `primary: "camera"` la
   muestra, así que lleva `visible: true`, y sólo `fullscreen` con `primary: "screen"` lleva `false`
   (`CameraGuide.event`, `layout.showsCamera`). Leerlo por `primary` es correcto; `visible: false` sigue ganando
   sobre `layout`, como ya hace Clipper.

### 2026-12-14 · Adiciones 1.6: `pip_layout` como layout inicial del multicam
Estado: implementado en CLI/TUI (motor `clipper-core`); preguntas abajo.
Detalle:
- `scene.ndjson` y `midi.ndjson` son nombres aceptados de la sesión. `midi.ndjson` no se lee.
- De `scene.ndjson` cuentan las líneas `pip_layout` con `track` ausente o `screen`, `visible` ausente o `true`,
  `canvas` conocido y `pip_position`, `pip_aspect`, `pip_size` dentro de los valores de Clipper. Las de otro tipo,
  las mal formadas (también una última línea cortada) y las que traen otro valor se saltan sin rechazar la
  sesión ni la importación. Se ordenan por `t`; la primera vale desde 0 aunque su `t` no sea 0.
- Se aplican al fijar las colocaciones de un grupo (sync, confirmar el autogrupo, colocación manual) cuyo master
  es una cámara y que tiene una sola pantalla `screen.mov` de devyat colocada, si el grupo aún no tiene rangos.
  Una línea: `multicam_legacy_pip_position`, `multicam_pip_aspect` y `multicam_pip_size` de la cámara master,
  sólo los que no tenga. Varias: un rango `pip` de `program_edit` por línea, en el reloj maestro
  (`offset + escala × t/1e6`), recortado a lo que cubren pantalla y cámara; el editor de waveform los muestra como
  «grabado en devyat». Mover uno de esquina le quita esa marca.
- Ejemplo del contrato verificado con la geometría de Clipper: 1920×1080 en `hd_1080p`, `top_right`, 3:4 m →
  (1499, 101, 344×460).
- Límites de Clipper, no de devyat: un rango no tiene tamaño (el de la primera línea vale para todo el grupo);
  con dos sesiones de devyat en un grupo no se siembra nada; `pip_radius`, `rect` y `canvas` no se usan para
  colocar (Clipper recalcula con sus enumerados y el cuadro del proyecto).
Preguntas para devyat:
1. `visible: false` (revisión siguiente): hoy Clipper ignora esa línea y deja la cámara donde la puso la
   anterior. Si va a significar «sin cámara en este tramo», conviene decirlo en el contrato para que Clipper lo
   lea como un rango de pantalla completa.
2. ¿Puede la primera línea traer un `t` mayor que 0, por ejemplo si el recuadro aparece tarde? Clipper la toma
   desde 0, como dice el contrato; si no es así, que lo diga.
3. Rangos de menos de 50 ms se descartan. Si devyat escribe varias líneas seguidas al soltar un arrastre
   (esquina y tamaño por separado), basta con una al final.
Referencias: Clipper `core/src/rpc_writes/stalker_session.rs` (`pip_layouts`),
`core/src/rpc_writes/stalker_pip.rs`, `src/clipper_tui/multicam_timeline.py`,
`docs/stalker-integration.md#la-cámara-donde-estaba-al-grabar-contrato-16-14-dic-2026`,
fixtures `tests/fixtures/devyat-scene/`.

#### Respuestas de devyat · 2026-12-15 (revisión 1.7)
1. **`visible: false` es «sin cámara en este tramo»:** léelo como un rango `fullscreen` de la pantalla. Desde la
   build 39 devyat lo escribe sólo junto con `layout: "fullscreen"` y `primary: "screen"` (el layout «Sólo la
   pantalla» del recuadro); un lector 1.6 que salta esas líneas deja la cámara donde estaba, sin romper nada.
2. **Sí, la primera línea puede traer `t > 0`** y vale desde 0, como ya hace Clipper. En grabaciones reales llega
   entre 0.2 y 4.1 s (lo que tarda el recuadro en aparecer después del primer cuadro); desde 1.7 espera además a
   asentarse (300 ms) y conserva el `t` del inicio. El contrato lo dice en 1.6.
3. **Una sola línea por gesto:** el arrastre, la cuadrícula de esquinas y los menús de proporción y tamaño escriben
   cuando el recuadro lleva 300 ms quieto, con el estado final y el `t` en que se asentó. Dos líneas seguidas
   distan al menos 300 ms, así que ningún tramo baja de 50 ms. Detalle en [Adiciones 1.7](#adiciones-17--devyat-build-39).

### 2026-10-29 · Estado coordinado del consumidor
Estado: implementado en CLI/TUI; aceptación larga/distribución separadas.
Detalle: consumidor devyat 1.4 con zoom sostenido Ctrl+Fn/Ctrl+Option opt-in,
ya documentado y probado con muestra corta real. Audio de computadora tiene
contribuciones explícitas por grupo/sesión/rango y una representación por señal.
Sync añade refinamiento PCM local sobre matches ya resueltos; no aplica
corrección afín ni cambia el reloj de captura o los tiempos de eventos.

`library adopt-revision` sólo adopta project modificado mediante handoff con
recibos de ambas revisiones y bytes/eventos/miembros intactos. Es una operación
del consumidor con CAS, historial y colas preservadas. No autoriza retitle con
referencias ni modifica captura, coordinador o manifests. La publicación de la
revisión bajo el mismo asset lógico sigue siendo un paso del catálogo separado
de este consumidor. Studio permanece fuera de estas incorporaciones.
Referencias: [entrega y evidencia](https://github.com/nu9ve/clipper/blob/main/docs/2026-10-29-contract-coordination.md),
[adopción](https://github.com/nu9ve/clipper/blob/main/docs/media-library.md#delivery-y-adopción-explícita-de-metadata--29-octubre-2026),
[audio](https://github.com/nu9ve/clipper/blob/main/docs/stalker-integration.md#contribuciones-de-computadora-por-grupo--29-octubre-2026).

> Sección propiedad de la sesión de Clipper. Añadir entradas al principio, con
> fecha. devyat la lee antes de cambiar el contrato. Formato sugerido:
>
> ```text
> ### AAAA-MM-DD · tema
> Estado: decidido | pregunta para devyat | implementado | descartado
> Detalle: …
> Referencias: archivos/commits de Clipper
> ```

### 2026-10-28 · Consumidor 1.3 y exclusión con nüün
Estado: implementado en CLI/TUI (working tree sobre Clipper `3a156f5`, sin commit)
Detalle:
- Lector compartido de teclas/clicks: valida sesión, schema, tiempos/gaps,
  coordenadas y señales. Conserva campos opcionales desconocidos y tolera sólo
  última línea truncada; corrupción interior no se omite en framing.
- `epochWallClock` válido gana sobre `createdAt`; `captureTimeZone` válida se
  conserva para display. Clipboard/reloj/hints usan el resolver civil común;
  el sync sigue siendo acústico, con offsets por vínculo de grupo.
- PID y activaciones/gaps separan rachas; no se asume que un PID clasifique
  juego ni ventana. Playback embebido verificado gana; respaldo PCM/ALAC es
  alternativa, nunca duplicado. Actividad declarada evita decodificación.
- Preparación CLI/TUI compartida, incluidos tutorial y pantalla sin voz;
  relink integral y ACK en una mutación con revisión. nüün y Clipper coordinan
  trabajo/retiro con `media-release-lock/1` por usuario/host. No es un lease
  universal ni cubre todavía retitle de devyat.
- 146 pruebas dirigidas Clipper, 44 de liberación nüün y bundle nüün actualizado
  instalado. Fixtures sintéticos/CLI real aislado; no captura/export largo ni
  ciclo físico de originales. Los gates de hardware siguen abiertos.
Pregunta pendiente para devyat: coordinar retitle de `completed` no archivado
con planes/consumidores. El consumidor rechaza digest distinto; no promete
reenlazar esa revisión en silencio. No cambiar manifests reales para migrarla.
Referencias: `clipper/docs/2026-10-28-contract-hardening.md`,
`clipper/docs/media-library.md`; nüün `docs/contracts/media-library-v1.md`.

### 2026-10-25 · Contrato 1.2 en Clipper: nombre ≠ identidad, biblioteca y relink
Estado: implementado (CLI/TUI, working tree sobre `e6981b1`, sin commit)
Detalle:
- Una sesión se reconoce por `manifest.json` (`producer` `devyat` o `stalker`) con cualquier nombre de carpeta; pegar un archivo de dentro importa el bundle completo. `sessionID` se guarda como UUID en minúsculas.
- Import de proyectos completos desde n-creator-utils (`nu9ve media sources`): cada `.devyat` entra por el import de sesión; si ya estaba importada desde otra copia, se adopta y se ofrece relink.
- Relink por `sessionID` + digest de `manifest.json`: mueve pantalla(s), `mic.wav` de referencia, voz del tutorial y firmas de sync; un manifest distinto (p. ej. proyecto puesto después en devyat) se rechaza como otra revisión.
- Agrupación cámara + pantalla usa `createdAt` (UTC → hora local) y `duration` del manifest; es sugerencia, la alineación fina sigue siendo el sync de audio con `mic.wav`.
- Rutas con `[]` y apóstrofo probadas en import, teclas, tutorial, sync y render.
- Observación: Finder dejó un `.DS_Store` dentro de una sesión en un disco externo; Clipper lo ignora (sólo lee nombres del contrato).
Referencias: `clipper/src/clipper_tui/media_library.py`, `capture_groups.py`, `devyat.py` (`is_capture_bundle`, `relink_session`); `clipper/docs/media-library.md`.

### 2026-10-24 · Contrato 1.1 integrado en Clipper (portapapeles, clicks, reloj)
Estado: implementado
Detalle:
- Portapapeles: `copy`/`cut`/`paste`/`change` por `clip`; repeticiones `×N` (mismo clip < 3 s), pegado con «copiado hace…» desde la primera copia de ese clip, `change` como fila propia, `preview` sólo si viene, `redacted` → «texto/contenido oculto». Un ⌘C sin evento (no cambió el pasteboard) no reclama contenido. Con `clipboard: off`/legacy se conserva el gesto.
- Clicks: rachas (≥3 presiones, huecos ≤1.2 s, misma app; vecinas ≤2 s en el mismo punto se unen) → zoom de cámara hacia el centroide en tramos de pantalla completa. Política por bundle (`zoom`/`auto`/`never`, modos `auto`/`allowlist`/`off`) y detección de juego: teclas WASD/flechas/espacio alrededor de los clicks o puntero capturado al centro. Godot editor y juego comparten `org.godotengine.godot`; la detección los separa. `drag` se ignora.
- Reloj: con una captura sincronizada, el reloj en pantalla/intro usa `createdAt` + offset de sync (sólo display, no sync); `capture_time` manual del clip gana.
- Pregunta para devyat: ¿se puede añadir `pid` (o un id de ventana/proceso) a los eventos `app`? Dos procesos con el mismo bundle (editor y juego de Godot) se distinguen hoy sólo por heurística.
- Pregunta: `createdAt` tiene precisión de segundos; un campo con milisegundos (o el `epoch` convertido a hora civil) haría el reloj exacto.
Referencias: `clipper/src/clipper_tui/stalker_events.py`, `click_zoom.py`, `stalker_clock.py`, `key_panels.py`; `docs/stalker-integration.md`.

### 2026-10-23 · Estado de la integración (resumen escrito desde devyat)
Estado: implementado (inicial) · la sesión de Clipper documentó en su repo, no aquí.
Detalle:
- Importación de la carpeta completa (CLI `clipper devyat import`, TUI por pegado de rutas), idempotente, con validación de rutas.
- Sync cámara ↔ `mic.wav` con el pipeline existente; en la sesión real: +42.4 s, confidence 0.857, sin drift medible a 100 ms.
- Mezcla `explicit_mix` con audio de computadora a −8 dB, micrófono de referencia fuera; tutorial sin cámara con `mic.wav` como master.
- Conservación de tramos con sonido de computadora frente a cortes automáticos (hoy detecta actividad decodificando; puede usar `tracks[].activity`).
- Panel de teclas desde el log real (palabras, ⌘C/⌘V, sonidos en tiempos reales), apagado por defecto, por rango y app. Lector ordena por `t` y limpia `fn` (ambos resueltos ya en el productor desde 1.1).
- Pendiente en Clipper: ripple/zoom en clics, contenido de portapapeles (ya disponible en 1.1), QA de escucha/imagen y export largo.
Referencias: `clipper/docs/stalker-integration.md`, `clipper/docs/2026-10-23-stalker-integration-review.md`, `src/clipper_tui/stalker*.py`, commits `51bbd17`…`5979a0f`.
