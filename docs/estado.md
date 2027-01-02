# Estado de devyat

Hasta el 28 de diciembre de 2026 la app se llamaba Stalker. Al abrirse por primera vez, devyat copia los ajustes de entonces; las grabaciones y las notas se quedan en su carpeta y se siguen abriendo. [Qué cambia](manual.md#si-usabas-stalker).

Qué está probado y qué no, hoy. En desarrollo temprano: **no la uses todavía como única copia de una grabación que no puedas repetir.**

| | Mac | Windows |
| --- | --- | --- |
| Versión | 0.6.0 | 0.7.0 |
| Requisitos | macOS 15 o posterior | Windows 11 x64, compilación 22000 o posterior, con H.264 o HEVC por hardware |
| Descarga | [0.6.0](https://github.com/nu9ve/devyat/releases/tag/v0.6.0), sólo para Apple Silicon, firmada y notarizada | [0.7.0.17](https://github.com/nu9ve/devyat/releases/tag/v0.7.0.17), firmada como `CN=nu9ve.xyz`, sin firma pública |
| Contrato con Clipper | [`devyat-clipper/1`](clipper-contract.md), revisión 1.9 | Revisión 1.9 |

## Mac

**Con pruebas automáticas:** el formato de la sesión, el origen común de todos los archivos, la voz, los eventos de teclado y mouse, el cambio de proyecto, las notas y su clasificación, el servidor MCP, la lectura de lo que dejó Stalker, y los deslizadores de Configuración: sus límites, que guardan una vez por gesto, el teclado en su cifra, los tiempos del corte de un sample y que caben enteros en los cinco skins. También qué muestra el panel, qué se avisa antes de grabar, el resumen de la sesión y el aviso de versiones nuevas.

**Visto en una Mac con Apple Silicon:** grabaciones cortas, con una nota de voz a la mitad, notas sueltas, el controlador (Launchpad Pro) solo y con el agente, y la ventana de escena.

**El instalador:** la app se instala sola desde su disco, con la caja, su música y dos estilos. El disco lleva sólo la app, para abrirla con doble clic; dentro se puede arrastrar en vez de pulsar «Instalar», y al salir el disco se expulsa. Visto con un disco de prueba: arrastrar, instalar, reemplazar la copia anterior, abrirla y expulsarse solo.

**La salida del instalador, desde la 0.6.0.** «Abrir devyat» da paso a la app al ritmo de la fanfarria con un diafragma en Moderno y tiras de película en Cartel. La demo permite cambiar entre español e inglés. La instalación sale en español.

**El panel, desde la 0.6.0:** muestra una cosa a la vez (permisos, qué se graba, la grabación y la sesión guardada), con los errores junto a su arreglo. Visto con datos de muestra en los cinco temas, claro y oscuro, y con una build de desarrollo que grabó una ventana de prueba, sin voz ni sonido: el resumen apareció solo al terminar, y con la ventana cerrada avisó sin crear nada.

**Versiones nuevas, desde la 0.6.0:** una vez al día como mucho, y nunca mientras se graba o se toma una nota, devyat lee las releases públicas de GitHub y avisa en el panel: descargar, después u omitir. No descarga ni instala nada, y se apaga en Configuración › Inicio. La app descargable abrió en una carpeta de prueba. Falta ver el aviso con una versión posterior de verdad.

**Falta comprobar:**

- el panel con la app instalada: dar los permisos desde cero, «Volver a abrir devyat», elegir una región desde él, abrirlo durante una grabación y recorrerlo con VoiceOver;
- el instalador con VoiceOver y con devyat grabando, y la descarga abierta en otra Mac;
- grabaciones de una y dos horas, y su exportación completa;
- diez minutos en silencio, y un micrófono que cambia a mitad de la grabación;
- un corte a propósito (`kill -9`, disco lleno, pantalla que se desconecta) y recuperar esa sesión;
- dos pantallas a la vez, una de ellas 4K;
- cuánto se separa un clic del cuadro en que se ve;
- que las ondas de la voz y la transición vayan fluidas en una grabación larga con la Mac cargada; en una corta con una nota (0.5.3) no hubo pausas;
- detener la grabación con una nota abierta: la nota siguió sin perder ni repetir audio en grabaciones de prueba (0.5.5); falta con voz de verdad, y con un micrófono que no se deje abrir o que se desconecte en ese momento;
- que un toque corto de ⌘⇧8 con la app ocupada no cuente como tecla sostenida, con el teclado de verdad (0.5.3);
- una nota mientras se graba con sólo la burbuja, o sólo la transición, en el video; las dos juntas ya se vieron;
- los deslizadores nuevos de Configuración (ganancia de voz, PiP, volúmenes y el corte de un sample) con ratón, trackpad y VoiceOver;
- VoiceOver en Controles;
- una Mac con Intel: el `.dmg` es sólo para Apple Silicon.

## Windows

**En desarrollo.** Al terminar la instalación se levanta la tapa y salen luz y chispas. En la demo se puede cambiar entre español e inglés. Al abrir la app desde el Setup, Moderno revela la ventana con un diafragma y Cartel con tiras de película. Falta revisar los dos estilos en la PC con sonido y animaciones activos.

**Visto en un PC, con una pantalla de 1920×1080:** instalar con doble clic y actualizar conservando sesiones y ajustes; grabar y detener con el atajo; diez minutos seguidos; terminar el motor o la app a mitad, sin perder lo grabado; una ventana que se mueve y se cierra; un campo de contraseña y una app excluida, que no quedan en el registro; y una sesión abierta en Clipper.

**La transcripción según el equipo:** con el agente 0.26.1 que trae el paquete, el modelo lo elige el agente por lo que la computadora aguanta, y una nota corta ya no paga por una ventana entera. En un procesador sin AVX2 y con Whisper small, una de 4 segundos tarda unos 12 y una de 16, unos 30 (voz sintética, medido con el agente solo). Con el idioma de las notas en automático se usa el de Windows, que puede no ser el que se habla: falta preguntarlo.

**Una nota mientras se graba, desde la 0.7.0.15:** la burbuja y la transición se ven siempre en la pantalla y quedan en `screen.mp4` por omisión, cada una con su interruptor en Configuración › Notas de voz; quien había elegido el interruptor único de antes lo conserva en los dos. Al detener la grabación, la nota sigue con su propio micrófono. Visto en grabaciones de prueba: las dos en el video, sólo una, sólo la otra y ninguna; y con un micrófono USB, la nota que cambió de micrófono salió idéntica, muestra por muestra, a otra que grabó todo de corrido. Falta con un micrófono que no se deje abrir o que se desconecte en ese momento, y con uno de otra frecuencia, que sólo está en las pruebas automáticas.

**El agente que trae el paquete, desde la 0.7.0.16:** al abrirse, devyat pone al día uno más viejo, y donde no hay ninguno enseña la hoja que lo ofrece. Hasta la 0.7.0.15 no hacía ninguna de las dos cosas: le decía al agente que era una prueba (`NU9VE_AGENT_DIR` con la carpeta de siempre), y uno instalado desde Configuración se copiaba sin arrancar solo. Visto con la app instalada: al abrirse pasó el agente del 0.26.0 al 0.26.1. Falta ver la hoja en un PC sin agente.

**Sin explicar:** una vez, con el disco y el procesador saturados, al terminar el motor a mitad `screen.mp4` quedó vacío. No se repitió en cinco intentos.

**Desde el cambio de nombre:** compila, sus pruebas de Rust y C# pasan, y su Setup la instaló en un PC que tenía la que se llamaba Stalker: Windows la quitó, con las grabaciones y los ajustes intactos, y la ventana se quedó en «Quitando la versión anterior». Corregido en el Setup (core `ded2018`). Con ese arreglo se actualizó de verdad, hoy a la 0.7.0.13: graba bien la pantalla, y las notas de voz reciben su texto. **El agente se actualiza solo** al abrir devyat, desde el 0.26.0: en la primera apertura de la 0.7.0.12 no ocurrió, sin causa conocida, aunque el relevo sale bien en una carpeta de prueba. Desde la 0.7.0.13, si falla lo intenta otra vez a los 10 segundos, al minuto y a los 5 minutos, y anota el motivo en `Preferencias\agent-offer.log`. El botón de las licencias de terceros las abre en el Bloc de notas. **Desde la 0.7.0.14, los programas llevan dentro el runtime de Visual C++:** antes, en un Windows recién instalado, la ventana podía abrir sin motor, así que no grababa, y las notas se quedaban sin texto. Está comprobado en los archivos del paquete; falta verla en un Windows recién instalado.

**El panel, una cosa a la vez, y el aviso de versiones nuevas, desde la 0.7.0.17:** como en la Mac. Qué se graba, la grabación con sus niveles y la sesión guardada con lo que hay en cada archivo; lo que impide grabar se dice antes de la cuenta atrás, con su arreglo al lado. La primera grabación, y cualquiera que se corte, abre el panel sin quitar el teclado a lo que se esté usando. La onda de la voz va junto al tiempo. Instalada con su Setup sobre la 0.7.0.16, con los ajustes y las grabaciones intactos; leyó las releases reales de GitHub. Visto en QA: el panel antes, durante y después de grabar cinco segundos con micrófono y sonido, y el aviso con una versión inventada. Falta ver a mano los errores con su arreglo y el panel en los otros temas.

**Falta comprobar:** ver lo que copia de Stalker; grabaciones largas, dos pantallas con escalas distintas, cámara, contraseñas en Chrome y Edge, controlador y luces reales, transcripción con una voz real, 150 % de escala, alto contraste, Narrador, y la firma pública. Qué está igual y qué cambia: [paridad con la Mac](windows-parity.md).

## Lo que no hace

- **Cámara dentro de la grabación:** la cámara sale en la escena en vivo, pero todavía no se guarda como archivo.
- **Cámara virtual:** no está hecha. Mientras tanto, la ventana de escena se comparte como cualquier ventana.
- **Tocar samples desde el controlador:** se guardan y se editan; aún no suenan desde un pad.
- **Reparar sola una sesión cortada:** la detecta, y la [CLI de recuperación](manual.md#cli-de-recuperación) saca lo que se pueda leer sin tocarla.
