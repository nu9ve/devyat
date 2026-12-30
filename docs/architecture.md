# Arquitectura

La captura en la Mac, como se diseñó en la 0.3.0, con lo que sumó la 0.5. Qué está probado: [estado](estado.md).

## Objetivo

Una app de barra de menú, local y de bajo consumo, que grabe como QuickTime
(iniciar y detener sin fricción) y produzca fuentes independientes y
sincronizadas para editar en Clipper. Nada corre en reposo; reabrir restaura
presets pero nunca inicia una grabación.

## Módulos

En `apps/mac`: el código en `Sources`, sus pruebas en `Tests`. Las demás carpetas del repo: [desarrollo](desarrollo.md#dónde-está-cada-cosa).

| Módulo | Responsabilidad |
| --- | --- |
| `DevyatCore` | Presets y biblioteca (v2, con migración), manifest v3, layout de sesión, contrato de eventos (`InputEvent`, `InputEventLog`) y derivación de highlights. Código puro y testeable. |
| `DevyatCapture` | `CaptureEngine` (resolución de fuentes, streams, permisos), `MediaWriter` (escritura), `SystemAudioTap` (Core Audio por app), `InputEventRecorder` (CGEventTap), `AudioMonitor` (medidores y prueba), `SessionFinalizer`/`VoiceExporter` (derivados al detener) y `ScreenBackupMuxer` (remux de respaldo). |
| `devyat` | Ciclo de vida AppKit, `NSStatusItem` + popover, ventana de configuración, atajo global, selector de región, notificaciones. |
| `devyat-session` | CLI de recuperación; nunca modifica una sesión. |

## Flujo de captura

```text
SCStream pantalla 1..N (420v) ─► cola media ─► screen.mov / screen-N.mov   (video HW)
                                    ▲                │
Audio compu: SCStream (todo) ───────┤                └─ pista a:0 PCM (sólo screen.mov)
          o Core Audio tap (apps) ──┤                      y sources/system.mov
Micrófono (SCStream) ───────────────┘──────────────► sources/mic.mov (+ mic-N.mov)
CGEventTap listen-only ─► ring buffer ─► events.ndjson (flush 1 s, cola utility)
Cola io (utility): manifest cada 5 s, espacio en disco cada 2 s
Al detener: finishWriting → mic.wav, highlights.json, remux sólo si hizo falta
```

### Un reloj, un origen

Se fija un epoch del host clock antes de iniciar streams. Cada PTS de
ScreenCaptureKit se convierte con `CMSyncConvertTime` desde
`SCStream.synchronizationClock`; el tap de Core Audio ya entrega host time
(`mHostTime`); los eventos de teclado se calibran contra `mach_absolute_time`.
Los samples previos al epoch se descartan.

**Todos los writers llaman `startSession(atSourceTime: epoch)`.** Por eso
`T_sesión = T_archivo` en cada archivo v3. Si un track empieza después, el MOV
lo representa con un empty edit (ffprobe lo muestra como `start_time`); no se
fabrica audio. El primer cuadro de pantalla se coloca en el epoch
(`firstFrameHeld`) para que el video no abra en negro. `firstPTS` queda en el
manifest como dato informativo.

Se conserva VFR: los cuadros `idle` de ScreenCaptureKit no se escriben y al
cerrar se repite la última imagen hasta el final. FPS es un máximo.

### Audio de la computadora dentro de screen.mov, en vivo

El writer de la pantalla principal tiene dos inputs: video y PCM del sistema
(formato conocido de antemano: 48 kHz estéreo con ScreenCaptureKit, o el que
reporte el tap). Cada buffer se añade a ese input y al de `sources/system.mov`.
Detener es sólo `finishWriting`.

Con ScreenCaptureKit, ese audio llega por una captura propia, sin imagen: cambiar
el filtro de una captura (`updateContentFilter`, al empezar y al terminar una nota
que sale en el video) corta su audio entre 60 y 90 ms.

### Una nota que sigue al detener la grabación

La nota usa el micrófono de la sesión. Al detener, la sesión se sella en ese
instante y, antes de soltar el micrófono, la nota abre el suyo
(`NoteRecorder.takeOver`): se unen por la hora de cada muestra, sin hueco ni voz
repetida. Si la sesión murió y ya no entrega audio, a los 2 s lo que falte queda en
silencio. Si no hay micrófono que abrir, la nota se guarda ahí. En Windows es igual, en
`NoteMicrophone::take_over`.

AVAssetWriter intercala inputs y podría retener video si el audio deja de
llegar. Si el video no está listo y no llegó audio en más de 1 s, se termina el
input de audio de `screen.mov` (se libera el video) y se avisa. Al detener,
`SessionFinalizer` reconstruye el audio completo de `screen.mov` desde
`sources/system.mov` con el remux passthrough (`method: remux`). Sólo en ese
caso se copia el video.

### Política de fallos

- **Sólo la pantalla interrumpe.** Error del writer de video, disco por debajo
  de 200 MiB o error de ScreenCaptureKit → sesión `interrupted`, archivos
  conservados.
- **El audio degrada.** Cambio de formato (otro dispositivo) → se cierra el
  segmento y continúa en `sources/mic-2.mov` (hasta 20). Timestamps fuera de
  orden, saturación o error del writer → se cierra esa pista con `issue` y
  aviso; el resto sigue.
- **Silencios.** Micrófono sin audio 8 s → aviso (no detiene). Con tap, sistema
  sin buffers 3 s → aviso (el tap entrega ceros en silencio, así que un corte
  indica una fuente caída). Huecos > 100 ms dentro de una pista quedan en
  `gaps`.
- Micrófono o sistema solicitados sin muestras → aviso; la sesión se completa.
- Finalizaciones concurrentes se coalescen; una sola ejecución.

### Colas

- `app.devyat.media` (userInitiated): callbacks de ScreenCaptureKit y
  appends. Sin E/S de archivos, JSON ni consultas de disco.
- `app.devyat.io` (utility): manifest atómico y espacio disponible. Escrituras
  serializadas: una posterior nunca adelanta a una anterior.
- Tap de Core Audio: hilo de tiempo real; copia el buffer y lo despacha a la
  cola media.
- CGEventTap: hilo propio con su run loop (no el main thread, para que un
  bloqueo de UI no haga que macOS deshabilite el tap).
- Lecturas con `AVAssetReader` en derivados: en GCD, nunca en el pool
  cooperativo de Swift (bloquearlo detiene otras tareas).

### Voz

`sources/mic.mov` se escribe tal como llega (todas las entradas, sin
procesar). `VoiceProcessor` aplica entrada → mono, ganancia y un limitador de
ataque instantáneo (techo -1 dBFS, release ~80 ms) en tres lugares que
comparten el mismo código: `mic.wav` al detener, el monitor de Configuración
(medidor, prueba, escucha en vivo) y el medidor del menú durante la grabación
(fórmula sin estado sobre el pico de la entrada elegida). En modo automático,
`VoiceLevelAnalyzer` mide el habla (percentil 90 de picos de ventanas de
50 ms por encima de -45 dBFS) en una primera pasada y una sola ganancia
(-12…+36 dB) lleva ese nivel al objetivo: sin bombeo. El resultado se
declara en `outputs.voiceRendering`. Durante la grabación no hay
procesamiento extra.

### Fuentes

- Pantalla/región: un `SCStream` por pantalla, excluyendo las ventanas y el
  audio de devyat. La región es un `sourceRect` en puntos de la pantalla.
- Pantallas adicionales: un stream y un writer más por pantalla, sin audio.
- Ventana: stream de la ventana; si el audio es “todo”, un segundo stream
  sólo de audio a pantalla completa (2×2 a 1 FPS) para no limitar el audio a
  esa app.
- Audio por app: `CATapDescription` (mezcla de apps o global excluyendo apps,
  siempre excluyendo devyat) + dispositivo agregado privado. Los bundle IDs se
  resuelven a procesos de audio al iniciar; los helpers
  (`com.google.Chrome.helper`) coinciden por prefijo.
- Entradas explícitas ausentes (pantalla, ventana, micrófono) bloquean el
  inicio; nunca se sustituyen en silencio.

### Video

H.264 o HEVC con `RequireHardwareAcceleratedVideoEncoder`: si el equipo no
puede, falla al iniciar en vez de caer a software. H.264 se limita a 4096 px.
SDR Rec.709. Captura 420v; sólo “Marcar clics dentro del video” usa BGRA.
Fragmentos de 1 s y luego 10 s.

### Biblioteca, nombre y finalización

Las sesiones van a una biblioteca durable (`~/Movies/devyat` por defecto), cuya
ruta se publica en `~/Library/Application Support/devyat/library.json` para
n-creator-utils. `SessionFiles.complete` es el único lugar que escribe
`completed`: sincroniza todos los archivos (`fsync` + un `F_FULLFSYNC`), con
proyecto renombra la carpeta con `renamex_np(RENAME_EXCL)` al nombre de
`MediaNaming` (copia de `media/layout.py`: slug, mitad a par, `-N[]`) y
reemplaza el manifest con un rename atómico. Corre en la cola de IO del writer
para que ninguna escritura vieja lo adelante. “Liberar” consulta
`nu9ve media captures` y sólo mueve a la Papelera lo elegido que siga
`archived: true`.

## Consumo

En reposo: sin streams, timers, enumeración, encoders ni red. Sólo el ícono y
el atajo. Configuración abierta: medidores (sesión de micrófono + stream o tap
sólo-audio) y una captura fija para la vista previa; todo se detiene al
cerrarla. Grabando: encoder por hardware, appends y un muestreo de salud por
segundo. Los niveles se calculan con `vDSP_maxmgv` sobre buffers que ya se
están escribiendo. Los eventos cuestan un struct por evento y un flush por
segundo (< 1 MB/h típico).

## Interfaz

- `NSStatusItem` propio (no `MenuBarExtra`) para que, grabando, un clic
  detenga. Clic derecho: menú corto. El popover se cierra al iniciar.
- Ventana de configuración AppKit con `NSHostingController`; avisa al modelo al
  abrirse/cerrarse para arrancar o parar monitores y vista previa.
- Atajo global con Carbon `RegisterEventHotKey` (no requiere permisos). El
  atajo y el clic de detener se filtran del registro de eventos.
- Selector de región: ventana transparente a pantalla completa, coordenadas en
  puntos con origen arriba a la izquierda.

## Pendiente

Cámara propia (webcam), composición/branding con Metal, pausa, atajo
configurable, HDR y reparación automática de sesiones
incompletas.

## Referencias primarias

- [ScreenCaptureKit](https://developer.apple.com/documentation/screencapturekit/capturing-screen-content-in-macos) · [WWDC24: salidas de pantalla, sistema y micrófono](https://developer.apple.com/videos/play/wwdc2024/10088/).
- [Core Audio taps](https://developer.apple.com/documentation/CoreAudio/capturing-system-audio-with-core-audio-taps).
- [AVAssetWriter: fragmentación](https://developer.apple.com/documentation/avfoundation/avassetwriter/moviefragmentinterval).
- [CGEvent taps y `CGRequestListenEventAccess`](https://developer.apple.com/documentation/coregraphics/cgrequestlisteneventaccess%28%29).

APIs comprobadas contra los headers del SDK macOS 26.5 local con deployment
target macOS 15.

## Revisión 0.5

Inicio al login mediante `SMAppService.mainApp`, preferencias de borrador y
última sesión, descubrimiento de recuperación en bibliotecas anteriores y
validación de volúmenes externos. Compresión de respaldos opt-in fuera de la
cola de captura, antes del estado `completed`, con verificación completa de
muestras/tiempos y reemplazo atómico. El flujo normal conserva PCM fragmentado.
La liberación ahora pertenece a nüün con revisión de dependencias y reenlace.
