# devyat en Windows frente a la Mac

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
| Cuenta atrás, preparar, grabar, detener y guardar | `devyat-engine/recording` | Igual |
| Atajos ⌘⇧9, ⌘⇧8 y ⌘⇧0 | `Devyat.Core/Shell`, `Devyat/Platform` | Ctrl+Mayús+9 y Ctrl+Mayús+8 en todo Windows; Ctrl+Mayús+0, la escena, con devyat al frente (en la Mac también es de la app). Si otra app tiene un atajo, devyat lo dice |
| Pantalla, ventana y región; hasta tres pantallas más | `devyat-capture/screen`, `Overlays/Region` | Igual. Si la imagen no cambia, se repite un cuadro cada segundo |
| H.264 y HEVC por hardware, tamaño, cuadros y calidad | `devyat-capture/video`, `VideoPage` | Igual, en `screen.mp4` (MP4 fragmentado) y no en `.mov` |
| El clic marcado en el video | `devyat-capture`, dibujado por devyat | Distinta: en la Mac lo dibuja el sistema. Hay que compararlos lado a lado |
| Poco espacio: avisa y pide una segunda pulsación | `devyat-session/library`, `recording` | Igual desde el atajo, el ícono y un control. Desde el panel o Configuración pregunta con un diálogo |
| No suspender el equipo mientras graba | `devyat-engine/os` | Igual |
| Al cerrar o apagar, guarda antes de salir | `devyat-engine/app`, `os` | Igual. Si `devyat.exe` muere, el motor también guarda |
| Marcadores, proyecto antes y durante, vistas | `recording`, `RecordingPage` | Igual |
| Recuadro de la cámara y tiempo, fuera del video | `Devyat/Overlays` | Igual, salvo la onda de la voz junto al tiempo, que en Windows falta. Una ventana que Windows no deja excluir no se muestra mientras graba |
| Escena en vivo y cámara | `devyat-stage`, `CameraPage`, `ScenePage` | Distinta a propósito en dos cosas: los efectos de cámara de macOS (retrato, luz de estudio) no existen en Windows 21H2, y la ventana sale en las grabaciones y, dentro de la escena, su propio hueco se ve oscuro, porque excluirla de la captura la borraría también de Zoom y OBS. Sin probar con una cámara |
| Cámara virtual | — | Fuera en las dos |
| **Audio** | | |
| Micrófono: entrada, ganancia, limitador, nivel automático | `devyat-voice`, `devyat-capture/audio` | Igual |
| `mic.wav` alineado, y segmentos al cambiar de micrófono | `devyat-voice`, `recorder` | Igual. Al pasar de 4 GB, RF64 en vez de CAF |
| Respaldo del micrófono y del sistema | `recorder` | WAV sin pérdida en vez de `.mov`; sin el interruptor de ALAC |
| Audio de la computadora: todo, o sólo estas apps | `devyat-capture/audio` | Igual. Una app elegida que se abre después entra sola |
| Todo menos varias apps | Lo mismo, en `AudioPage` | Distinta: Windows sólo deja excluir una, y la página lo dice |
| Medidores, «Probar 3 s y escuchar», escuchar en vivo | `devyat-engine/monitor`, `AudioPage` | Igual |
| **Entrada y privacidad** | | |
| Teclado, clics, scroll, cursor, app activa y `highlights.json` | `devyat-capture/input`, `devyat-events` | Igual, con códigos de Windows y `platform` en la cabecera |
| Nada de los campos de contraseña | `devyat-capture/input` | Distinta: se reconocen por UI Automation. Las terminales no avisan, y la página lo dice |
| Apps excluidas: no se registra nada con una al frente | `devyat-events`, `InputPage` | Igual |
| Portapapeles sin rutas ni secretos | `devyat-events`, `devyat-capture/input` | Igual |
| Ventanas de administrador | — | Distinta: Windows no deja ver su teclado ni su mouse desde devyat |
| **Sesiones** | | |
| Manifest v3, nombres, cierre y recuperación | `devyat-session` | Igual, con las diferencias a propósito de su sistema |
| Presets y `library.json`, con respaldo si están dañados | `devyat-session/library` | Igual |
| Proyecto a la última sesión, con nüün | `devyat-suite/nuun/retitle` | **Espera a nüün:** el lado de devyat está hecho (registro, relevo, candados, `installed::find`), pero `retitle_capture` de nüün sólo existe en Unix. Hasta que lo porte, devyat lo dice y no ofrece el cambio |
| Sesiones con copia en nüün | `devyat-suite/nuun/archive`, `StoragePage` | Igual: sólo las muestra |
| CLI de recuperación | `devyat-engine.exe` | Igual, y suma `record`. `backup` deja un MP4 común. `voice` lee WAV |
| **Notas de voz** | | |
| Tocar o mantener, burbuja, fondo, otra entrada, recorte | `devyat-engine/notes`, `Overlays/Notes` | Igual, también al grabar: la burbuja y la transición quedan en el video por omisión, cada una con su interruptor, y la nota sigue al detener la grabación. **Distinta** si algo de la nota va en el video: lo de atrás se queda quieto, y la ola de salida parte de cómo estaba la pantalla al empezar, porque Windows no deja sacar una ventana de una sola captura |
| Notas de Navi y de otros dispositivos en Recientes | `devyat-suite/notes/others` | **De más:** la Mac todavía no las muestra. Sólo se leen; las de otro equipo llegan sin audio |
| Notas en una biblioteca de red (`\\equipo\carpeta`) | `nu9ve-items` | Igual |
| Una nota cortada se termina al volver a abrir | `devyat-suite/notes/finish` | Igual |
| Transcripción | `devyat-suite/speech`, `devyat-engine/notes/speech`, `SpeechPart` | **Distinta:** al guardar, con el modelo que el agente elige según el equipo (`speech_v1`) y que se instala con un botón en Notas; nunca en vivo. Las que se quedaron sin texto lo reciben también. Una nota ya guardada en la que no se oyó voz se conserva; la Mac, que lo sabe al momento, la descarta |
| Clasificar | `devyat-suite/router` | Igual |
| Notas por MCP, con permiso y deshacer | `devyat-suite/mcp`, `NotesPage` | Igual; la lista se actualiza sola |
| **En vivo y sistema** | | |
| Controlador: aprender, conflictos, fábrica, luces de los pads | `devyat-engine/controller`, `ControlsPage` | Igual. Con el agente, «Aprender» le pide el aparato prestado un momento: WinMM lo da a un solo programa |
| Controlador compartido y página de la suite | `devyat-engine/controller/surface.rs` | Igual, salvo `midi.ndjson`: con el agente no se escribe, porque devyat no puede leer a la vez un puerto que tiene otro programa |
| Luces de la casa y «En el aire» | `devyat-engine/lights`, `LightsPage` | Igual |
| Samples | `devyat-suite/samples`, `SamplesPage` | Igual: WAV, M4A, AIFF y CAF. AIFF, CAF y los cortes se guardan en WAV; quitar uno lo manda a la Papelera de reciclaje |
| Sonidos de la interfaz | `Devyat/Platform/Sounds` | Igual: el paquete sale de `nu9ve-sound-export` en el PC, con las voces de los skins. Los sonidos salen centrados y con su duración natural; en la Mac, uno sostenido dura lo que el gesto. **Falta que alguien lo escuche** |
| Panel, una cosa a la vez | `Panel/PanelView.cs` | **Falta:** en Windows sigue todo en una columna. Hay que llevar el selector de pantalla, ventana o región, el aviso de lo que falta antes de grabar con su arreglo, la vista de la grabación y el resumen de la sesión guardada. Los permisos no aplican: Windows no los pide |
| Ícono, menú, avisos y Apariencia | `Devyat/Platform`, `Panel`, `Settings` | Igual, junto al reloj en vez de la barra de menús. Windows no deja escribir junto al ícono: el tiempo va en su texto al pasar el mouse y en el recuadro flotante |
| Inicio con el sistema, `devyat://` | `Devyat/Platform`, el paquete | Igual |
| Cuenta y oferta del agente | `AccountPage`, piezas del core | Igual |
| Señal de grabación para la suite | `devyat-suite/signal` | Igual, con reloj `qpc`. En reposo no hay archivo: la app y la consola lo comparten |
