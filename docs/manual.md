# Manual de devyat

¿Venías de Stalker, su nombre hasta el 28 de diciembre de 2026? [Qué cambia](#si-usabas-stalker).

Todo lo que hace la app y cómo se usa, con el detalle que no cabe en el [README](../README.es.md). Describe la Mac; lo de Windows está en [su sección](#devyat-en-windows). Para compilarla: [desarrollo](desarrollo.md).

## Qué hace

- **Grabar como QuickTime.** ⌘⇧9 inicia. Para detener: ⌘⇧9 o un clic en el
  ícono rojo de la barra. Al detener queda una carpeta nueva en la biblioteca
  (por defecto `~/Movies/devyat`) sin recodificar ni copiar el video. La
  compresión opcional de respaldos de audio agrega tiempo de finalización.
- **El recuadro de la cámara, fuera del video:** al grabar, la pantalla muestra
  dónde pondrá Clipper la cámara en multicam, con sus mismas medidas (por omisión
  arriba a la derecha, 3:4, M), y dentro el tiempo y una onda pequeña de tu voz: si se
  mueve, el micrófono te oye; plana es silencio, y sin micrófono no aparece. Si algo falla,
  un triángulo amarillo y debajo el motivo, unos segundos; después lo dice al pasar el
  mouse. Se arrastra a otra esquina o se
  manda con la cuadrícula de esquinas; proporción, tamaño y layout se eligen de un clic,
  y además del PiP están los de Clipper (`split_focus`, `doors`, `diptych`, pantalla o
  cámara completa…), con un dibujo de cómo quedará. Cada gesto deja una línea en
  `scene.ndjson` (`pip_layout`, `devyat-clipper` 1.7) para que Clipper empiece con la
  cámara ahí. devyat deja
  fuera de la captura y de `events.ndjson` sus propias ventanas. En Grabación →
  Pantalla se cambia por sólo el tiempo, o nada.
- **Notas de voz (⌘⇧8, el pad):** un toque empieza y otro termina; mantenido, graba
  hasta soltar. Una ola sale del centro y deja la pantalla desenfocada detrás (sigue en
  movimiento, o quieta si se elige); de ella sube una burbuja con el nivel de la voz y lo
  que se oye. Un clic la termina; al guardar revienta y otra ola deja la pantalla nítida.
  La ola, el fondo y la burbuja cambian con el tema de Apariencia. Grabando la
  pantalla se ve igual, con el recuadro de la cámara a la vista encima del fondo, y la
  burbuja y la transición quedan en el video (el recuadro, no); cada una se apaga
  aparte en Notas. La grabación y la nota se detienen por separado: si se detiene antes
  la grabación (⌘⇧9), la nota sigue con su propio micrófono, sin cortarse, hasta que se
  termine con ⌘⇧8. Al empezar revisa el micrófono: sin entrada o sin señal lo dice en la
  burbuja, con «Otra entrada» y «Configuración». Una nota vacía o de menos de 0,7 s no se
  guarda, y al guardar se corta el silencio del principio y del final. Cada nota es un
  elemento `note` (`nu9ve-items-v1`) con su audio y su transcripción, que nüün y nove leen.
- **Las notas se clasifican solas, sin modelo y sin salir de la Mac:** al llegar la
  transcripción, devyat lee la primera frase y pone etiquetas en la nota: «Tarea: …» o
  «Hay que…» da `tipo:tarea`; «En curado, …», `app:curado`; «Claude, revisa…»,
  `para:claude`; el nombre de un proyecto de nüün, `proyecto:<slug>`; tus palabras de
  Configuración › Notas de voz › Clasificar, `tema:<palabra>`. Compara sin mayúsculas ni
  acentos y conoce lo que la transcripción hace con los nombres («Non» o «Nun» es nüün).
  Se revisan por grupos con `devyat-session notes digest` (abajo) o en la Bandeja de
  nüün; por MCP, `note_list` filtra por `tag`.
- **Proyecto y país opcionales, cuando lo sepas:** grabar nunca pide nada.
  El proyecto se escribe antes, **durante** la grabación (se aplica al
  detener, sin interrumpir) o **después**, desde el resumen de la sesión
  (“Ponerle proyecto…”; “Última sesión” en el panel lo vuelve a abrir). Con proyecto la carpeta toma el nombre del archivo de media de
  n-creator-utils (`26OCT24-195850_DEVYAT_03-48_MX-PROYECTO[].devyat`) y el
  manifest guarda `project`. “Sugerencias” ofrece el último proyecto de
  devyat y los proyectos de n-creator-utils (importaciones de SD); nunca se
  aplica uno solo. Sin proyecto todo funciona como antes.
- **Biblioteca con espacio a la vista:** el panel dice cuánto cabe con el preset, en
  minutos u horas, y al pasar el mouse, el espacio libre; con menos de 30 min (o 2 GB) pide
  confirmación antes de grabar.
- **Archivo y liberación con nüün:** consulta copias verificadas con `media captures`.
  Para retirar originales abre nüün, cuyo plan revisa dependencias y reenlace de
  Clipper. devyat ya no mueve sesiones directamente a la Papelera.
- **Inicio y memoria:** opción “Abrir devyat al iniciar sesión” en Configuración;
  recuerda el proyecto pendiente y la última sesión. Detecta sesiones incompletas
  en la biblioteca actual y anteriores; no reinicia grabaciones automáticamente.
- **Respaldos compactos opcionales:** captura PCM fragmentado y, al detener,
  intenta ALAC sin pérdida en `sources/*.mov`. Verifica muestras y tiempos antes
  de sustituir; si falla o no ahorra espacio, conserva PCM. Si respaldas las seis
  entradas de una interfaz, el encoder probado no las admite y siguen en PCM.
- **`screen.mov` listo para ver:** pantalla con encoder por hardware + el audio
  de la computadora, escrito en vivo. El micrófono nunca entra ahí.
- **`mic.wav` aparte:** la voz, alineada al t=0 de `screen.mov`. Se arrastran
  los dos a cualquier editor y quedan sincronizados.
- **Voz al nivel correcto:** eliges la entrada de tu interfaz (por ejemplo la
  entrada 1 de una Komplete Audio 6, en mono), ganancia fija o automática
  (una sola ganancia por toma para que tu voz quede en ~-12 dBFS) y un
  limitador a -1 dBFS. Se aplica a `mic.wav`, a los medidores y a la prueba;
  `sources/mic.mov` guarda esa entrada sin tocar (en una Komplete Audio 6, ~0.35
  GB/h en vez de ~2 GB/h). “Respaldar todas las entradas” guarda las seis, por si
  grabas algo más en las otras; con “Todas, como llegan” se guardan siempre todas.
- **Un solo reloj:** todos los archivos empiezan en el mismo instante. El
  segundo X de `screen.mov` es el segundo X de `mic.wav` y de los eventos.
- **Audio de la computadora definible:** todo lo que suena, sólo ciertas apps,
  o todo excepto ciertas apps (Core Audio taps). El micrófono se elige
  explícitamente.
- **Monitor y prueba:** medidores en Configuración (la voz ya procesada),
  “Probar 3 s y escuchar” con ganancia sugerida para llegar a -12 dB, y
  escucha en vivo de la voz procesada con audífonos. Durante la grabación,
  medidores de voz y de computadora en el menú.
- **Teclado, mouse y portapapeles (opcional, cada uno por separado):**
  `events.ndjson` con teclas, combinaciones, clics, scroll, cursor, app activa
  y copiar/pegar (tipo de contenido y nombres+extensión de archivos copiados
  desde Finder; nunca rutas, pesos ni contraseñas). Al detener se genera
  `highlights.json` con comandos de terminal, atajos, secuencias de flechas,
  ráfagas de clics y cada copia con sus pegados (un triple ⌘C cuenta como
  una). También registra cuándo se presionan/sueltan Ctrl y Fn, con posición
  inicial si el cursor está activado. **Mantener Ctrl+Fn** deja la señal para
  un zoom que sigue al mouse en Clipper CLI/TUI. Ver
  [gesto y límites](input-events.md#ctrlfn-mantenidos-para-zoom-y-seguimiento).
- **Actividad de audio:** el manifest marca cuándo sonó la computadora y
  cuándo hablaste, para que Clipper no corte esos tramos, sin costo extra.
- **Varias fuentes:** pantalla, ventana o región (seleccionable arrastrando),
  hasta 3 pantallas extra a la vez y “vistas” (recortes con nombre) que no
  cuestan nada al grabar.
- **Robusto:** sólo un fallo de pantalla interrumpe la sesión. Si el micrófono
  cambia de dispositivo, la grabación continúa en otro segmento; si una pista
  de audio falla, se cierra con aviso y la pantalla sigue. Escritura
  fragmentada, manifest cada 5 s y detección de sesiones incompletas.
- **Controlador MIDI (opcional):** Configuración → Controles. Con un Launchpad
  Pro (modo programmer) o un DDJ-SB se graba y se detiene, se ponen marcadores
  y se eligen presets desde el aparato, y sus LEDs muestran el estado: grabando
  late en rojo y el preset activo se enciende en verde dentro de su grupo. Cada
  acción se asigna con «Aprender». Los marcadores van a `scene.ndjson`, con el
  `t` de la sesión. Si se tocó el aparato durante la grabación, sus mensajes van a
  `midi.ndjson` en forma compacta: sólo los cambios (notas, CC y pitch bend), sin el
  reloj ni la presión de canal; una sesión sin tocarlo no lo tiene. Apagado no abre
  CoreMIDI, y encendido sólo escucha eventos.
  Con el agente de la suite (`nu9ve agent` 0.3.0, [`nu9ve-surface-v1`](../vendor/nu9ve-core/contracts/nu9ve-surface-v1.md)),
  el aparato lo maneja el agente y sirve a varias apps: la página sigue a la app
  del frente y, mientras devyat graba, «Record» y «Click» siguen siendo suyos.
  Sin agente, devyat lo abre solo.
- **Configuración por grupos:** Grabar (Grabación, Audio, Teclado y mouse, Video), En vivo (Cámara,
  Escena, Luces, Controles, Samples) y Sistema (Almacenamiento con nüün dentro, Inicio, Apariencia). Las
  páginas con algo en vivo van en dos columnas (opciones a la izquierda, vista previa o medidores a la
  derecha) y las explicaciones están en el ⓘ de cada sección.
- **Deslizadores:** la ganancia de voz, el PiP y los volúmenes de los sonidos se arrastran o se escriben en su cifra.
  Con el foco en uno, las flechas lo mueven un paso, con ⇧ cuatro y con ⌥ una décima; ⌥ también afina al arrastrar. El
  doble clic en el deslizador lo devuelve a su valor de fábrica, y la rueda lo mueve si el puntero ya reposaba sobre él.
  Todos se aplican mientras los mueves y se guardan una vez, al terminar.
- **Samples:** un audio de más de 30 s pide un corte. «Desde» y «Duración» se arrastran o se escriben como `1:05`,
  `1:02:05` o `90`, y van de décima en décima (⇧ con las flechas, de segundo en segundo). La duración nunca pasa del
  final del archivo: la cifra es lo que se guarda. Mientras escribes, Return toma la cifra y Esc la descarta; fuera de
  ella, Return guarda el corte y Esc cierra la hoja.
- **Cámara:** Configuración → Cámara muestra la escena en vivo tal como sale (pantalla, cámara y PiP), con
  las mismas fuentes que la ventana de escena y sólo mientras la página está a la vista. Ahí se elige la
  cámara (la de las capas sin `uniqueID`), el espejo, y la forma del PiP: rectángulo, esquinas redondeadas o
  círculo, tamaño, borde suave y sombra, guardados en `scenes.json` (`mask`, `feather`, `shadow` en la capa;
  aditivos, sin cambiar `schemaVersion`). Abre los efectos de video de macOS. No se graba: `camera.mov`
  llegará con `devyat-clipper` 1.6, apagado por omisión.
- **Ventana de escena (E1a):** ⌘⇧0, el menú de la barra, Configuración → Escena o el
  Launchpad abren una ventana con la escena en vivo para compartirla como ventana en Zoom,
  Meet u OBS: pantalla, cámara en PiP (con esquinas redondeadas y espejo) o cámara sola, con
  corte o fundido. Las escenas están en `Application Support/devyat/scenes.json`
  (pantalla, cámara por `uniqueID`, fondos; rectángulos de 0 a 1). Compositor en Metal y
  fuentes propias (un `SCStream` aparte y una `AVCaptureSession` por cámara): la grabación no
  cambia, y con la ventana cerrada no corre nada. Mientras hay cámara encendida, la barra de
  menús muestra un punto. Grabando, cada cambio de escena o de PiP va a `scene.ndjson` con el
  `t` de la sesión. En el Launchpad: las escenas en la fila de abajo, la ventana en «User» y el
  PiP en «Double» y «Duplicate» (con un mapa nuevo o «Volver a fábrica»).
- **Luces de la suite (L1, `nu9ve-lights-v1`):** con el agente 0.4.0, Configuración → Luces muestra
  los puentes Hue (con «Emparejar»: pulsar el botón del puente en 30 s), las luces y los looks de
  devyat y de la suite, con favoritos y «Guardar lo que hay ahora». Acciones para un pad:
  `lights.look.select` (un look, con su transición o `look/slow`), `lights.toggle` y
  `lights.brightness` (pasos de 25 %). El LED del pad toma el color exacto del look o de lo que muestra
  la luz (`#rrggbb` en `rgb`, el SysEx RGB del Launchpad Pro); un perfil sin RGB o un agente
  anterior al 0.4.1 muestra el más cercano de los nueve. Una escena puede poner un look con `"lights": {"look", "transition"}` en `scenes.json`, y
  grabando cada cambio va a `scene.ndjson` como línea `lights`. Todo pasa por el agente: devyat
  nunca le habla al puente. Sin agente 0.4.0, no hay pestaña ni acciones.
  **Favoritos en el Launchpad:** los looks marcados con ★ van solos, en orden, a la segunda fila de pads
  (`pad-2-1` a `pad-2-8`; la de abajo sigue con las escenas). Un pad de esa fila con otra acción la conserva
  y los favoritos lo saltan; uno con un look sigue a los favoritos. Sin el agente no se toca la fila.
  **Al grabar** (L2, «EN EL AIRE»): en Luces se elige un look que devyat pone con la retención
  `devyat-recording` mientras graba; al detener la suelta con «Lenta» y el agente devuelve lo que había,
  salvo lo que la persona cambió a mano. Por omisión, ninguno. Si devyat se cerró grabando, suelta la
  retención que quedó cuando vuelve a ver al agente.
- **Eficiente:** nada corre en reposo. La cola de muestras sólo escribe; el
  disco y el manifest se atienden en otra cola. Captura 420v (la mitad de
  ancho de banda que BGRA) y encoder por hardware obligatorio.

## Instalarla en la Mac

Con [la descarga](https://github.com/nu9ve/devyat/releases/tag/v0.6.0), para Apple Silicon: abre el disco, haz doble clic en devyat y elige «Instalar». Se copia a
Aplicaciones, o adonde ya la tengas, sin pedir contraseña; la versión anterior se queda hasta que la nueva está completa.
Puedes elegir entre dos estilos, Moderno y Cartel: cambian la caja, la música y el ícono de la app, que luego se cambia en
Apariencia. Si devyat está grabando, el instalador espera. M silencia y Esc cierra. Con «Prefiero arrastrar»,
el ícono y la carpeta salen ahí mismo: suelta uno sobre la otra y se instala igual. Al salir, el disco se expulsa solo; la
descarga la borras tú.

En los instaladores de desarrollo de Mac y Windows, los broches saltan y la tapa se levanta al terminar.
La demo permite cambiar entre español e inglés. Al pulsar «Abrir devyat», la app arranca mientras suena la fanfarria.
La demostración reproduce la transición sin abrir la app.
En Moderno se abre un diafragma y en Cartel suben tiras de película. El dibujo no usa la cámara.
Si silencias el instalador o activas Reducir movimiento, se omite esa animación.

**Las versiones nuevas** se avisan solas, desde la 0.6.0 en Mac y la 0.7.0.17 en Windows: como mucho una vez al día, y nunca mientras grabas, devyat pregunta a GitHub si hay una más nueva y lo dice en el panel. «Descargar…» abre la página de descargas; «Después» vuelve a avisar en tres días y «Omitir» espera a la siguiente. No manda nada tuyo ni instala por su cuenta. Se apaga en Configuración › Inicio, y «Buscar actualizaciones…», en el menú del clic derecho, pregunta en ese momento.

## Permisos

macOS no pregunta nada al abrir la app, y nada se graba. Mientras falta el permiso de la pantalla, el panel
muestra los dos que importan, pantalla y micrófono, cada uno con su botón, y espera ahí mientras vas a Ajustes. macOS
aplica el de la pantalla al volver a abrir la app: «Volver a abrir devyat» lo hace. Los demás aparecen al necesitarlos:

| Permiso | Cuándo |
| --- | --- |
| Grabación de pantalla | Al pulsar «Permitir» en el panel o en Configuración |
| Micrófono | Al pulsar «Permitir», o al empezar una grabación con voz o una nota |
| Grabación de audio del sistema | Si eliges “sólo estas apps” o “todo excepto” |
| Monitoreo de entrada | Si activas el registro de teclado |
| Cámara | Al abrir una escena con cámara |
| Notificaciones | La primera vez que se guarda una sesión |
| Carpeta elegida | La primera vez que se guarda en una carpeta protegida (Descargas, Escritorio, un disco externo) |

Si un permiso aparece concedido en Ajustes pero la app no lo ve: salir de
devyat, quitar sus entradas viejas (o `tccutil reset ScreenCapture
app.nu9ve.devyat`; el del teclado es `ListenEvent`), abrir la app, conceder y volver a abrirla.

### Si usabas Stalker

La app se llamó así hasta el 28 de diciembre de 2026. Al abrir devyat por primera vez:

- **Tus grabaciones siguen donde estaban,** en `~/Movies/Stalker` (`Videos\Stalker` en Windows), con su nombre. devyat
  las abre, las recupera y les cambia el proyecto. Las nuevas van a `~/Movies/devyat`; si habías elegido otra carpeta,
  se respeta.
- **Buscarla:** en Spotlight y Raycast también sale si escribes «Stalker», «ScreenBender» o «BendScreen» (la app de Mac,
  desde la 0.5.1).
- **Tus ajustes se copian solos:** presets, escenas, samples, apariencia, controles y luces. Lo anterior no se borra.
- **Tus notas de voz siguen en la lista,** con su audio en la carpeta de antes.
- **macOS vuelve a pedir los permisos,** porque para el sistema es otra app. En Ajustes del Sistema, quita las entradas
  de Stalker. Si la abrías al iniciar sesión, enciéndelo otra vez en Configuración.
- **nüün y Clipper tienen que ser de esa fecha o posteriores** para ver las grabaciones nuevas.

## Usarla

### Flujo

El panel de la barra muestra una cosa a la vez: los permisos, qué se graba, la grabación o la sesión guardada. La
primera vez que abres devyat aparece solo; después, abrirla desde Finder enseña Configuración.

1. Clic en el ícono → elegir pantalla, ventana o región, tu voz y lo que suena → **Grabar** (o ⌘⇧9).
   El panel se cierra solo; el ícono muestra el reloj. El preset está arriba a la derecha. Opcional: cuenta
   regresiva de 3/5/10 s. Si falta algo (un permiso, la ventana, el micrófono elegido), el panel lo dice antes de
   empezar, con el botón que lo arregla, también cuando grabas con el atajo.
2. Grabar. Clic derecho → **Ver la grabación** abre el panel con el tiempo, los niveles, la nota de voz, el
   marcador y el proyecto. Si algo se degrada (por ejemplo, el micrófono deja de llegar), el
   ícono cambia a ⚠︎ y el aviso aparece en el menú; la pantalla sigue grabando.
3. Detener con ⌘⇧9 o un clic en el ícono. Llega una notificación “Grabación
   guardada”; al hacer clic se abre la carpeta. El panel dice cuánto duró, qué hay en cada archivo y la muestra en
   Finder; tras la primera grabación, o si algo salió mal, aparece solo.

Con un controlador MIDI, lo mismo desde el aparato. Con poco espacio, el primer
«grabar» parpadea en naranja y un segundo, antes de 4 s, graba: un diálogo
quedaría escondido detrás de la app con la que se está transmitiendo.

**Configuración…** (⌘,) abre una ventana con barra lateral: Grabación (preset, qué
se graba, qué pasa al grabar, el recuadro de la cámara y las vistas), Audio (computadora, micrófono y
monitor), Teclado y mouse, Video, Controles, Escena, Luces (con el agente 0.4.0), Biblioteca, nüün y Apariencia. Recuerda la
sección y el marco. Arriba, en una sola fila junto a los botones de ventana (`macos-app-v1` §1),
la identidad, el estado y «Grabar»; con un skin de barra propia, esa fila va debajo. La vista previa sólo corre mientras esa
ventana está abierta, y los monitores, sólo en la página Audio: ninguna otra abre el micrófono.

**Apariencia «Девять»** («nueve» en ruso, de ahí devyat):
tema de la suite (`Nu9veTheme`) en Configuración, «Acerca de» y el panel de la
barra, incluida la barra de título. Modo sistema/claro/oscuro, color con presets
Красный (rojo constructivista, por defecto), Зона, Сепия y Бетон o uno propio, y
skins Cristal (por defecto), Macintosh, Windows 9x, Terminal (estilo Matrix) y
Gótico, con las barras de época de `NuMacShell`. Macintosh y Windows 9x usan
por defecto la época «Con tu color» («Original» es la de 1 bit y plata);
Macintosh empieza en claro aunque el sistema esté oscuro. **Ícono:** Bender (ScreenBender, por
omisión) u Original («devyat»), aplicado al arrancar antes de la primera ventana (`AppIconSwitcher`);
Finder muestra siempre el Bender. El ícono de la barra de menús no cambia con eso: la plantilla
monocroma del Bender en reposo, rojo al grabar y naranja con problemas. Nada del
tema corre mientras se graba.

Presets incluidos: **Clean** (pantalla + compu + voz), **Multicam** (micrófono
como referencia de sync con una cámara externa) y **Tutorial** (además, atajos
y clics).

### Ajustar la voz

En **Configuración → Micrófono**: dispositivo (muestra cuántas entradas
tiene), **Entrada** (“Entrada 1 · mono” para un micrófono en la entrada 1),
**Nivel de voz** y **Limitador**:

| Nivel | Qué hace | Cuándo |
| --- | --- | --- |
| Original | `mic.wav` con el nivel grabado | Si ya calibraste la ganancia en la interfaz |
| Ganancia fija | Sube/baja N dB; medidores y prueba muestran exactamente el resultado | Setup estable |
| Automático al detener | Mide toda la toma y aplica una sola ganancia para que el habla quede en el objetivo (por defecto -12 dBFS) | Niveles que varían entre sesiones |

Con **Probar 3 s** devyat mide tu voz y sugiere la ganancia; “Usar como
ganancia fija” la aplica. El limitador evita picos por encima de -1 dBFS.
La ganancia fija va de −12 a +36 dB, de medio en medio.
La ganancia de entrada de la interfaz sigue siendo lo primero: digital sube
también el ruido.

## devyat en Windows

Graba lo mismo y deja la misma carpeta de sesión para Clipper. Un motor en Rust
(`devyat-engine.exe`) graba y guarda, y una app en WinUI 3 (`devyat.exe`) pone el ícono,
el panel, Configuración y lo que se ve al grabar. Versión 0.7.0, contrato
`devyat-clipper/1` revisión 1.9. Es una versión temprana: faltan
[pruebas a mano](estado.md#windows). Qué está igual, distinto o falta, función
por función: [tabla de paridad](windows-parity.md).

**Requisitos.** Windows 11 x64 (compilación 22000 o más nueva) y una tarjeta de video que
codifique H.264 o HEVC por hardware. Windows no pide permiso para grabar la pantalla ni el
teclado. Para el micrófono y la cámara deben estar encendidos en Configuración de Windows ›
Privacidad y seguridad.

| Atajo | Qué hace |
| --- | --- |
| Ctrl+Mayús+9 | Graba o detiene. También con un clic en el ícono rojo, junto al reloj |
| Ctrl+Mayús+8 | Nota de voz: un toque empieza y otro termina; mantenido, graba hasta soltar |
| Ctrl+Mayús+0 | Abre o cierra la ventana de escena, con devyat al frente |

Si otra app ya tiene un atajo, el panel lo dice.

**El panel** se abre con un clic en el ícono y muestra una cosa a la vez: qué se graba, la grabación o la sesión guardada.
Intro hace lo del botón grande. Si falta algo para grabar (la ventana, el micrófono elegido, o el micrófono apagado en
Windows), lo dice antes de empezar con el botón que lo arregla.

| Qué | Dónde |
| --- | --- |
| Sesiones, notas (`Notes`) y samples (`Samples`) | `Videos\devyat`, o la carpeta que elijas en Almacenamiento |
| Presets, ajustes y escenas | `%LOCALAPPDATA%\devyat` |
| Lo que comparte con la suite: registro, señal de grabación, elementos | `%LOCALAPPDATA%\nu9ve` |

Desinstalar no borra ninguna de las tres.

**Instalarla.** [La descarga](https://github.com/nu9ve/devyat/releases/tag/v0.7.0.16) es un solo archivo, `devyatSetup-<versión>-windows-x64.exe`. nu9ve firma sus descargas con un
certificado propio, `CN=nu9ve.xyz`, por el que no responde nadie más: SmartScreen avisa al abrirlo («Más información» →
«Ejecutar de todas formas») y, la primera vez, el Setup ofrece confiar en ese certificado, que es lo único que pide permiso
de administrador. Al terminar quita la versión que se llamaba Stalker, si está cerrada, y conserva tus grabaciones y
ajustes; «iniciar con Windows» se enciende otra vez en Configuración.

**Distinto de la Mac:**

- `screen.mp4` en vez de `screen.mov`, y los respaldos de `sources\` en WAV, sin pérdida y sin
  la opción de compactarlos. El nombre de cada archivo está en el manifest.
- «Todo menos una app»: Windows sólo deja dejar fuera una del audio.
- Las notas pasan a texto **después de guardarlas**, con un modelo que corre en esta computadora. Se instala una vez
  con un botón en Configuración › Notas de voz, que dice cuánto pesa; antes de eso guardan sólo su audio, y al
  instalarlo se transcriben también ésas. En la Mac el texto sale mientras hablas.
- Si la burbuja o la transición de una nota quedan en el video, lo de atrás se queda quieto mientras hablas, y la
  ola de salida parte de cómo estaba la pantalla al empezar la nota. Con las dos apagadas en Configuración › Notas de
  voz, sigue en movimiento.
- Con el controlador compartido por el agente de la suite no se escribe `midi.ndjson`.
- Poner proyecto a una sesión ya grabada espera a que nüün lo permita en Windows.
- Los campos de contraseña que Windows reconoce no se registran. **Una terminal no avisa**
  cuándo escribes una contraseña: exclúyela si registras el teclado.
- Lo que tecleas en una ventana de administrador no se registra: Windows no lo deja ver.

**Por consola**, `devyat-engine` tiene los comandos de [recuperación](#cli-de-recuperación) y de
notas, y graba sin abrir la app. Funciona en cualquier terminal con devyat instalado:

```powershell
devyat-engine record --seconds 60        # con el preset elegido; Ctrl+C detiene y guarda antes
devyat-engine info "$HOME\Videos\devyat\<sesión>.devyat"
```

Para probar sin tocar tus datos, `DEVYAT_QA_ROOT` con una carpeta absoluta lleva allí los
ajustes, la biblioteca, lo de la suite y la papelera. Cómo se hablan la app y el motor:
[su contrato](windows-engine-api.md).

## Carpeta de sesión

```text
~/Movies/devyat/devyat_2026-10-23_18-00-00.devyat/   # con proyecto: 26OCT23-180000_DEVYAT_12-31_MX-PROYECTO[].devyat
  screen.mov        # video + audio de la computadora (a:0). Abre tal cual en QuickTime
  screen-2.mov      # sólo si grabas pantallas adicionales
  mic.wav           # voz; su t=0 es el t=0 de screen.mov; mismo largo que la sesión
  events.ndjson     # opcional: teclado, mouse, app activa
  highlights.json   # opcional: comandos, atajos, navegación, ráfagas de clics
  manifest.json     # contrato v3 (docs/clipper-contract.md); `project` opcional
  sources/
    system.mov      # audio de la computadora independiente, fragmentado
    mic.mov         # micrófono original fragmentado: la entrada elegida, o todas (mic-2.mov… si cambió de dispositivo)
```

El nombre de la carpeta no es identidad: lo es `sessionID` del manifest.
`status: completed` es la última escritura de la grabación: antes se
sincronizan todos los archivos a disco y, con proyecto, se renombra la carpeta
(rename atómico, `-2[]` si el nombre existe). La única escritura posterior es
poner o cambiar el proyecto mediante retitle coordinado con nüün: requiere
exclusión vigente de editor/catálogo, planes y dependencias comprobados y CAS
sobre el manifest. `archived: false` por sí solo no autoriza escribir. devyat
conserva el escritor exclusivo de manifest y bundle; tags del catálogo no los
modifican. Una interrupción deja un journal pendiente, nunca un éxito parcial.
Una sesión archivada o referenciada por Clipper no se reescribe. Si se corta antes, la sesión queda
`finalizing` y aparece en “sesiones incompletas”. Editar a mano un bundle
completo cambia el digest de su manifest: n-creator-utils lo verá como no
archivado.

Si la app se cierra de golpe pueden faltar derivados, muestras aún no volcadas
o la cola del último fragmento; no se garantiza recuperar el último segundo.
`mic.wav` y `highlights.json` se regeneran desde las fuentes legibles con la CLI,
siempre fuera del bundle; una sesión incompleta no se marca completa automáticamente.
Durante captura, los respaldos son PCM
16-bit sin procesar (sin reducción de ruido, AGC ni mezcla); la opción ALAC al
finalizar conserva esas mismas muestras y canales cuando el encoder los admite.
MP3 no es una
opción nativa en macOS; WAV es sin pérdida. Más de ~4 GB de voz se guarda
como `mic.caf`.

## Proyecto después de completar

La UI y la CLI usan `RetitleClient` → `retitle_capture` del motor de nüün →
`devyat-session nuun-retitle`. Configurar en nüün el ejecutable actualizado
`stalker_executable`; reiniciar procesos anteriores. El botón de la UI confirma
que no hay consumidores externos usando la sesión. Equivalente CLI:

```sh
apps/mac/.build/debug/devyat-session retitle /ruta/sesion.devyat "Proyecto" MX --confirm-no-external-consumers
```

Mismo intento conserva UUID/ruta/hash originales para reintentar. Coordinador
caído, versiones incompatibles, planes, archivo o dependencias desconocidas
bloquean con explicación. Con nüün actualizado, reintentar un journal `pending`
revalida origen/destino y despacha la recuperación bajo los mismos locks e ID.
No borrar journals ni usar `archived:false` como desbloqueo.
El protocolo es de nüün: [stalker-retitle-v1](https://github.com/nu9ve/nuun/blob/main/docs/contracts/stalker-retitle-v1.md).

Para capturas archivadas o referenciadas, nüün ya ofrece `media publish-revision`:
crea una copia nueva, solicita el patch de devyat y publica recibos/historial.
Después Clipper CLI/TUI requiere plan y adopción explícita. La copia anterior
se conserva y las colas antiguas siguen bloqueando retiro. La UI oculta las
acciones sin capacidades disponibles; grabar y recuperar sigue siendo local.

## CLI de recuperación

Los comandos de recuperación no modifican la sesión; cada uno escribe fuera.
`retitle` es una operación de metadata separada, coordinada con nüün.

```sh
swift run --package-path apps/mac devyat-session info /ruta/sesion.devyat
swift run --package-path apps/mac devyat-session inspect /ruta/sesion.devyat  # bytes y formatos observados
swift run --package-path apps/mac devyat-session voice /ruta/sesion.devyat ~/Desktop/voz.wav
swift run --package-path apps/mac devyat-session backup /ruta/sesion.devyat ~/Desktop/pantalla+audio.mov
swift run --package-path apps/mac devyat-session highlights /ruta/sesion.devyat ~/Desktop/highlights.json
```

Lee manifests v1, v2 y v3. `info` muestra el proyecto si lo hay.

```sh
swift run --package-path apps/mac devyat-session archived ~/Downloads           # qué sesiones tienen copia de archivo verificada
# Para liberar: abrir nüün y revisar su plan con dependencias/reenlace.
# --trash ya no elimina originales.
```

### Notas

```sh
devyat-session notes classify --dry-run   # qué etiquetas pondría a las notas que ya hay, sin escribir
devyat-session notes classify             # las escribe: una versión nueva por nota que cambia (writer.lock)
devyat-session notes digest --since 1d    # las notas de un día, agrupadas por etiqueta (sólo lectura)
devyat-session notes digest --tag tipo:tarea --format json
devyat-session notes digest --tag app:    # todas las de alguna app
```

`--since` acepta `12h`, `1d`, `2w`, un día (`2026-12-14`) o una fecha RFC 3339. Las notas
sin etiqueta van al final. Reclasificar recalcula sólo las etiquetas de devyat (`para:`,
`tipo:`, `app:`, `proyecto:`, `tema:`) y deja las demás. `NU9VE_ITEMS_DIR` apunta a otra
carpeta de elementos (una copia, para probar). En el bundle, `devyat-session` es
`devyat.app/Contents/MacOS/devyat-session` y lee las palabras propias de la app.

## Configuración

- Presets: `~/Library/Application Support/devyat/presets.json` (biblioteca v2;
  la v1 de 0.2 se migra al leerla y sólo se reescribe al guardar).
- Controlador MIDI: `~/Library/Application Support/nu9ve/controllers/_/devyat.json`,
  junto a los mapas de las demás apps, donde lo lee el agente de la suite. El
  `controllers.json` de la build 12, en la carpeta de ajustes, se copia una vez
  (mapa control → acción por dispositivo, con el formato de
  [`nu9ve-controller-map-v1`](../vendor/nu9ve-core/contracts/nu9ve-controller-map-v1.md);
  la lectura, las luces y los perfiles son `Nu9veMIDI` del core). Un archivo ilegible se conserva y no se reescribe.
- Biblioteca por defecto: `~/Movies/devyat`. Quien seguía en un default anterior
  (`~/Downloads` en 0.3, `~/Movies/Stalker` hasta el 28 de diciembre de 2026) pasa a ella con un aviso; una carpeta elegida a mano se
  respeta. Las sesiones existentes nunca se mueven.
- La ruta se publica para otras apps en
  `~/Library/Application Support/devyat/library.json`
  (`devyat-library/1`: `path`, `previous[]`, `updatedAt` y `recentSession`,
  la última sesión con proyecto, para que n-creator-utils sugiera ese
  proyecto en la siguiente importación de SD).
- Proyecto anterior, borrador pendiente, última sesión, país por defecto y, si se eligió a mano, la ruta
  del motor de nüün se guardan en `presets.json`.
- **nüün por el registro de la suite** ([`nu9ve-registry-v1` §10](../vendor/nu9ve-core/contracts/nu9ve-registry-v1.md)):
  devyat usa el motor que la nüün instalada anota al arrancar en
  `~/Library/Application Support/nu9ve/installed/nuun.json`, comprobado dentro de su bundle y con su firma
  (`InstalledApps.find`). No busca en `/Applications`, el `PATH` ni un checkout: si nüün no está, lo dice
  («no está instalada» o «su motor no pasó la comprobación»). Todo va por `nuun-engine serve` con `EngineClient`,
  un hijo que vive lo que dura la llamada: `projects`, `integration_capabilities`, `captures`, `retitle_operations`
  y la escritura `retitle_capture`, que nüün acepta de otra app con su mismo candado (desde nüün `5eb2dee`, build
  `0faabe8cbf00`). devyat ya no usa `rpc`. `NUUN_ENGINE` (absoluta) o el motor elegido en Configuración ganan, para
  QA y desarrollo; un `nu9ve.py` elegido a mano sigue siendo la CLI de Python de las pruebas de puente.
- Si los presets están dañados o son de una versión futura, se conserva el
  archivo y se bloquea grabar hasta restablecer (con copia de respaldo).

## Qué avisa a otras apps

**Señal de grabación** ([`nu9ve-recording-v1`](../vendor/nu9ve-core/contracts/nu9ve-recording-v1.md)):
devyat avisa a las demás apps de la suite que está grabando, para que callen sus
sonidos y avisos y alineen su línea de tiempo. Escribe
`~/Library/Application Support/nu9ve/recording/devyat.json` sólo al cambiar de
estado: `preparing` desde la cuenta atrás, `recording` en cuanto fija el epoch,
`finalizing` al dejar de capturar e `idle` con la sesión escrita. Después manda
la notificación distribuida `app.nu9ve.recording.changed`. Lleva el `session_id`
del manifiesto (en minúsculas), el epoch del reloj de host y qué tipos de fuente
graba (`screen`, `system_audio`, `microphone`), nunca rutas, proyecto ni qué
pantalla o micrófono. Al salir borra el archivo; si devyat muere grabando, el
archivo queda, pero su proceso ya no está vivo y no cuenta. En QA va dentro de
`DEVYAT_QA_ROOT` (o en `NU9VE_RECORDING_DIR`, si es absoluta), así que nunca calla
a las apps de verdad. Un fallo al escribirla se anota en el registro del sistema
(`app.nu9ve.devyat`, categoría `recording-signal`) y nunca detiene una grabación.
