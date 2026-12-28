# Stalker en Windows frente a la Mac

Qué está igual, qué es distinto a propósito y qué falta. Lo que se ha visto funcionar está en [estado](estado.md#windows).

## Lo que no puede ser igual

- **El texto en vivo de una nota:** la Mac lo escribe mientras hablas con `SpeechAnalyzer`. En Windows lo hace el agente con un modelo local que lee archivos enteros, así que el texto llega después de guardar; durante una grabación espera a que termine, para no quitarle procesador.
- **«Todo menos varias apps»** no existe en Windows: excluye una.
- **Fn** no llega a las apps: el gesto sostenido es Ctrl+Alt, que Clipper ya acepta como Ctrl+Option.

## Función por función

Función por función, leyendo el código de las dos. **Igual**: hace lo mismo, con sus reglas y sus textos. **Distinta**: a propósito, y dice en qué. **Falta**: no está, y dice qué espera. «Igual» sale de comparar el código; lo que hay que ver funcionando está en [estado](estado.md#windows).

| Función en la Mac | Dónde está en Windows | Cómo queda |
| --- | --- | --- |
| **Grabar** | | |
| Cuenta atrás, preparar, grabar, detener y guardar | `stalker-engine/recording` | Igual |
| Atajos ⌘⇧9, ⌘⇧8 y ⌘⇧0 | `Stalker.Core/Shell`, `Stalker/Platform` | Ctrl+Mayús+9 y Ctrl+Mayús+8 en todo Windows; Ctrl+Mayús+0, la escena, con Stalker al frente (en la Mac también es de la app). Si otra app tiene un atajo, Stalker lo dice |
| Pantalla, ventana y región; hasta tres pantallas más | `stalker-capture/screen`, `Overlays/Region` | Igual. Si la imagen no cambia, se repite un cuadro cada segundo |
| H.264 y HEVC por hardware, tamaño, cuadros y calidad | `stalker-capture/video`, `VideoPage` | Igual, en `screen.mp4` (MP4 fragmentado) y no en `.mov` |
| El clic marcado en el video | `stalker-capture`, dibujado por Stalker | Distinta: en la Mac lo dibuja el sistema. Hay que compararlos lado a lado |
| Poco espacio: avisa y pide una segunda pulsación | `stalker-session/library`, `recording` | Igual desde el atajo, el ícono y un control. Desde el panel o Configuración pregunta con un diálogo |
| No suspender el equipo mientras graba | `stalker-engine/os` | Igual |
| Al cerrar o apagar, guarda antes de salir | `stalker-engine/app`, `os` | Igual. Si `Stalker.exe` muere, el motor también guarda |
| Marcadores, proyecto antes y durante, vistas | `recording`, `RecordingPage` | Igual |
| Recuadro de la cámara y tiempo, fuera del video | `Stalker/Overlays` | Igual. Una ventana que Windows no deja excluir no se muestra mientras graba |
| Escena en vivo y cámara | `stalker-stage`, `CameraPage`, `ScenePage` | Distinta a propósito en dos cosas: los efectos de cámara de macOS (retrato, luz de estudio) no existen en Windows 21H2, y la ventana sale en las grabaciones y, dentro de la escena, su propio hueco se ve oscuro, porque excluirla de la captura la borraría también de Zoom y OBS. Sin probar con una cámara |
| Cámara virtual | — | Fuera en las dos |
| **Audio** | | |
| Micrófono: entrada, ganancia, limitador, nivel automático | `stalker-voice`, `stalker-capture/audio` | Igual |
| `mic.wav` alineado, y segmentos al cambiar de micrófono | `stalker-voice`, `recorder` | Igual. Al pasar de 4 GB, RF64 en vez de CAF |
| Respaldo del micrófono y del sistema | `recorder` | WAV sin pérdida en vez de `.mov`; sin el interruptor de ALAC |
| Audio de la computadora: todo, o sólo estas apps | `stalker-capture/audio` | Igual. Una app elegida que se abre después entra sola |
| Todo menos varias apps | Lo mismo, en `AudioPage` | Distinta: Windows sólo deja excluir una, y la página lo dice |
| Medidores, «Probar 3 s y escuchar», escuchar en vivo | `stalker-engine/monitor`, `AudioPage` | Igual |
| **Entrada y privacidad** | | |
| Teclado, clics, scroll, cursor, app activa y `highlights.json` | `stalker-capture/input`, `stalker-events` | Igual, con códigos de Windows y `platform` en la cabecera |
| Nada de los campos de contraseña | `stalker-capture/input` | Distinta: se reconocen por UI Automation. Las terminales no avisan, y la página lo dice |
| Apps excluidas: no se registra nada con una al frente | `stalker-events`, `InputPage` | Igual |
| Portapapeles sin rutas ni secretos | `stalker-events`, `stalker-capture/input` | Igual |
| Ventanas de administrador | — | Distinta: Windows no deja ver su teclado ni su mouse desde Stalker |
| **Sesiones** | | |
| Manifest v3, nombres, cierre y recuperación | `stalker-session` | Igual, con las diferencias a propósito de su sistema |
| Presets y `library.json`, con respaldo si están dañados | `stalker-session/library` | Igual |
| Proyecto a la última sesión, con nüün | `stalker-suite/nuun/retitle` | **Espera a nüün:** el lado de Stalker está hecho (registro, relevo, candados, `installed::find`), pero `retitle_capture` de nüün sólo existe en Unix. Hasta que lo porte, Stalker lo dice y no ofrece el cambio |
| Sesiones con copia en nüün | `stalker-suite/nuun/archive`, `StoragePage` | Igual: sólo las muestra |
| CLI de recuperación | `stalker-engine.exe` | Igual, y suma `record`. `backup` deja un MP4 común. `voice` lee WAV |
| **Notas de voz** | | |
| Tocar o mantener, burbuja, fondo, otra entrada, recorte | `stalker-engine/notes`, `Overlays/Notes` | Igual, salvo el fondo desenfocado cuando la nota sale en el video: ahí es un color fijo |
| Notas de Navi y de otros dispositivos en Recientes | `stalker-suite/notes/others` | **De más:** la Mac todavía no las muestra. Sólo se leen; las de otro equipo llegan sin audio |
| Notas en una biblioteca de red (`\\equipo\carpeta`) | `nu9ve-items` | Igual |
| Una nota cortada se termina al volver a abrir | `stalker-suite/notes/finish` | Igual |
| Transcripción | `stalker-suite/speech`, `stalker-engine/notes/speech`, `SpeechPart` | **Distinta:** al guardar, con el modelo del agente (`speech_v1`) que se instala con un botón en Notas; nunca en vivo. Las que se quedaron sin texto lo reciben también. Una nota ya guardada en la que no se oyó voz se conserva; la Mac, que lo sabe al momento, la descarta |
| Clasificar | `stalker-suite/router` | Igual |
| Notas por MCP, con permiso y deshacer | `stalker-suite/mcp`, `NotesPage` | Igual; la lista se actualiza sola |
| **En vivo y sistema** | | |
| Controlador: aprender, conflictos, fábrica, luces de los pads | `stalker-engine/controller`, `ControlsPage` | Igual. Con el agente, «Aprender» le pide el aparato prestado un momento: WinMM lo da a un solo programa |
| Controlador compartido y página de la suite | `stalker-engine/controller/surface.rs` | Igual, salvo `midi.ndjson`: con el agente no se escribe, porque Stalker no puede leer a la vez un puerto que tiene otro programa |
| Luces de la casa y «En el aire» | `stalker-engine/lights`, `LightsPage` | Igual |
| Samples | `stalker-suite/samples`, `SamplesPage` | Igual: WAV, M4A, AIFF y CAF. AIFF, CAF y los cortes se guardan en WAV; quitar uno lo manda a la Papelera de reciclaje |
| Sonidos de la interfaz | `Stalker/Platform/Sounds` | Igual: el paquete sale de `nu9ve-sound-export` en el PC, con las voces de los skins. Los sonidos salen centrados y con su duración natural; en la Mac, uno sostenido dura lo que el gesto. **Falta que alguien lo escuche** |
| Ícono, menú, panel, avisos y Apariencia | `Stalker/Platform`, `Panel`, `Settings` | Igual, junto al reloj en vez de la barra de menús. Windows no deja escribir junto al ícono: el tiempo va en su texto al pasar el mouse y en el recuadro flotante |
| Inicio con el sistema, `stalker://` | `Stalker/Platform`, el paquete | Igual |
| Cuenta y oferta del agente | `AccountPage`, piezas del core | Igual |
| Señal de grabación para la suite | `stalker-suite/signal` | Igual, con reloj `qpc`. En reposo no hay archivo: la app y la consola lo comparten |
