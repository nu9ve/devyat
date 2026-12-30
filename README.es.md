<p align="center">
  <img src="docs/assets/icon.svg" width="96" height="96" alt="devyat">
</p>
<h1 align="center">devyat</h1>
<p align="center">Graba tu pantalla. Quédate con archivos listos para editar.<br>Un grabador discreto que vive en la barra de menús.</p>
<p align="center"><a href="README.md">English</a> · <a href="docs/manual.md">Manual</a> · <a href="docs/estado.md">Estado</a> · <a href="#descargar">Descargar</a> · <a href="docs/desarrollo.md">Compilarla</a> · Hecho por <a href="https://nu9ve.xyz">nu9ve</a></p>

Pulsa un atajo, haz lo tuyo y púlsalo otra vez. **devyat** deja una carpeta con tu pantalla, tu voz y el sonido de la computadora en archivos separados que empiezan en el mismo instante. Los arrastras a cualquier editor y quedan alineados.

Tus grabaciones se quedan en tu computadora, y funciona sin cuenta.

## Qué trae

- **Tu voz, aparte.** `mic.wav` tiene sólo tu voz, a un nivel parejo, y `screen.mov` la pantalla con el sonido de la computadora. También se conserva lo que grabó el micrófono, sin tocar.
- **El sonido que elijas.** Todo lo que suena, sólo algunas apps o todo menos algunas. Sin instalar un controlador de audio virtual.
- **Pantalla, ventana o región,** con hasta tres pantallas más a la vez.
- **Teclas y clics, si los quieres.** Un registro opcional de atajos, clics y copias, a tiempo con el video, para hacer zooms y rótulos después. Sólo el preset Tutorial lo trae encendido.
- **Notas de voz.** Un toque graba una nota, también mientras grabas. En la Mac se vuelve texto mientras hablas, con macOS 26; en Windows, al guardarla, con un modelo que corre en tu computadora.
- **Una escena en vivo.** Tu pantalla y tu cámara en una ventana que puedes compartir en Zoom, Meet u OBS.
- **A mano.** Empieza, detén, marca un momento o cambia de escena desde un controlador MIDI, y pon tus luces Hue al salir al aire.
- **Difícil de perder.** Los archivos se escriben por partes mientras grabas. Si algo se corta, devyat encuentra la sesión y un comando recupera lo que se pueda leer.

Cada sesión es una carpeta común. [Clipper](docs/clipper-contract.md), el editor de nu9ve, la lee completa; cualquier otro editor abre sus archivos.

## Antes de empezar

> **En desarrollo temprano · 0.5.5.** Las grabaciones cortas funcionan en Apple Silicon. Falta comprobar las de una hora o más, así que no la uses como única copia de algo que no puedas repetir. [Qué está probado y qué no](docs/estado.md).

- *Devyat* es nueve en ruso.
- La versión de Mac y la de Windows tienen [algunas diferencias](docs/windows-parity.md), y cada una lleva su propio número.

## Descargar

**[Descarga devyat para Mac](https://github.com/nu9ve/devyat/releases/tag/v0.5.5)**, para Apple Silicon (M1 o posterior) con macOS 15 o posterior. Firmada y notarizada por Apple. Abre el disco, haz doble clic en devyat y elige **Instalar**.

**[Descarga devyat para Windows](https://github.com/nu9ve/devyat/releases/tag/v0.7.0.16)**, para Windows 11 de 64 bits. Todavía no tiene una firma pública: Windows avisa (**Más información → Ejecutar de todas formas**) y, la primera vez, el instalador pide confiar en el certificado de nu9ve, con permiso de administrador. La página de la descarga explica cada paso y cómo contarnos qué pasó.

## Compilarla

En macOS 15 o posterior, con Xcode, Rust y Homebrew. Primero, [qué instalar](docs/desarrollo.md#macos); después:

```sh
git clone https://github.com/nu9ve/devyat.git
cd devyat
zsh scripts/install.sh    # la compila, la pone en ~/Applications y la abre
```

Haz clic en el ícono de la barra de menús, elige una pantalla, una ventana o una región, y graba. ⌘⇧9 también empieza, y detiene. macOS pide cada permiso la primera vez que hace falta, nunca al abrir la app. Las grabaciones van a `~/Movies/devyat`.

Para Windows, [sus pasos](docs/desarrollo.md#windows).

## Tu privacidad

- Nada se graba al abrir la app, y el ícono de la barra se pone rojo mientras graba.
- El registro del teclado viene apagado, salvo en el preset Tutorial. Se salta los campos de contraseña que el sistema reconoce y las apps que excluyas. **Una terminal no avisa cuándo escribes una contraseña:** exclúyela si registras el teclado.
- Un asistente sólo ve el texto de tus notas si se lo permites, y puedes deshacer lo que escriba. [Cómo](docs/mcp.md).

## Más

[Manual](docs/manual.md) · [Arquitectura](docs/architecture.md) · [Formato de la sesión](docs/clipper-contract.md) · [Eventos de teclado y mouse](docs/input-events.md) · [Contribuir](CONTRIBUTING.md) · [Seguridad](SECURITY.md)

## Licencia

El código y los documentos van bajo **MIT o Apache-2.0, a elección de quien los use** ([LICENSE-MIT](LICENSE-MIT), [LICENSE-APACHE](LICENSE-APACHE)). La app lleva las licencias de las bibliotecas de terceros de su agente, en Acerca de.

Los nombres nu9ve, devyat y ScreenBender, y sus logotipos e íconos, son marcas y esa licencia no los cubre. Si haces un fork, ponle tu nombre y tu ícono.
